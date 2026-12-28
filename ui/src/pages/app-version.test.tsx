import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { createMemoryRouter } from "react-router";
import { RouterProvider } from "react-router/dom";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import { AppVersionContext } from "@/client/hooks/use-app-version";
import { useUnsavedChanges } from "@/client/hooks/use-unsaved-changes";
import { changeLocale } from "@/client/i18n";
import { reloadPage } from "@/client/reload-page";
import { UnsavedChangesGate } from "@/ui/organisms/unsaved-changes-gate";
import { UpdateNotice } from "@/ui/organisms/update-notice";

vi.mock("@/client/reload-page", () => ({ reloadPage: vi.fn() }));

const MINUTE = 60_000;
const NOTICE = /A new version/;

let health: () => Response;
let asked: number;
let clock: number;

const json = (value: unknown, status = 200) => new Response(JSON.stringify(value), { status });
const running = (version: string) => () => json({ version });
const down = () => {
  throw new TypeError("restarting");
};

vi.stubGlobal("fetch", async (url: string) => {
  if (url === "/api/health") {
    asked += 1;
    return health();
  }
  if (url === "/api/profiles") return json([]);
  if (url === "/api/connections/k1") return json({ id: "k1", system: "postgresql", server: "db", username: "ann" });
  if (url === "/api/connections/k1/databases") return json([{ name: "shop" }]);
  if (url === "/api/connections/k1/database-sizes") return json([]);
  throw new TypeError(`No reply for ${url}`);
});

beforeEach(async () => {
  localStorage.clear();
  sessionStorage.clear();
  await changeLocale("en");
  health = running("1.3.0");
  asked = 0;
  clock = 0;
  const now = Date.now.bind(Date);
  vi.spyOn(Date, "now").mockImplementation(() => now() + clock);
  vi.mocked(reloadPage).mockClear();
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
});

function open(url = "/") {
  history.replaceState(null, "", url);
  render(<App />);
}

async function comeBack(after = 2 * MINUTE) {
  clock += after;
  await act(async () => {
    window.dispatchEvent(new Event("focus"));
  });
}

test("shows the version on the first page", async () => {
  open();
  expect(await screen.findByText("Version 1.3.0")).toBeTruthy();
  expect(screen.queryByText(NOTICE)).toBeNull();
});

test("shows the version after connecting, in the header and in the menu of a small screen", async () => {
  open("/c/k1");
  expect(await screen.findByText("Version 1.3.0")).toBeTruthy();
  expect(screen.getByText("v1.3.0")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Settings and log out" }));
  expect(screen.getByRole("menu").textContent).toContain("Version 1.3.0");
});

test("tells about a new version only after it changes, and reloads only when asked", async () => {
  open("/c/k1");
  await screen.findByText("v1.3.0");
  await comeBack();
  expect(asked).toBe(2);
  expect(screen.queryByText(NOTICE)).toBeNull();

  health = running("1.4.0");
  await comeBack();
  const notice = await screen.findByText("A new version (1.4.0) is running. Reload the page to use it.");
  expect(notice.closest("[aria-live='polite']")).toBeTruthy();
  expect(screen.getByText("v1.4.0")).toBeTruthy();
  expect(reloadPage).not.toHaveBeenCalled();

  screen.getByRole("button", { name: "Reload page" }).focus();
  await userEvent.keyboard("{Enter}");
  expect(reloadPage).toHaveBeenCalledOnce();
});

test("tells about a new version on the first page too", async () => {
  open();
  await screen.findByText("Version 1.3.0");
  health = running("1.4.0");
  await comeBack();
  await userEvent.click(await screen.findByRole("button", { name: "Reload page" }));
  expect(reloadPage).toHaveBeenCalledOnce();
});

test("asks again on focus after five seconds, and only once for several focus events", async () => {
  open();
  await screen.findByText("Version 1.3.0");
  await comeBack(2_000);
  expect(asked).toBe(1);
  await comeBack(3_000);
  expect(asked).toBe(2);
  await comeBack(1_000);
  await comeBack(1_000);
  expect(asked).toBe(2);
  await comeBack(5_000);
  await comeBack(0);
  await comeBack(1_000);
  expect(asked).toBe(3);
});

test("asks again after a while without any focus change", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  open();
  await screen.findByText("Version 1.3.0");
  health = running("1.4.0");
  await act(() => vi.advanceTimersByTimeAsync(5 * MINUTE));
  expect(await screen.findByText(NOTICE)).toBeTruthy();
});

test("says nothing when the version cannot be loaded", async () => {
  health = down;
  open();
  await screen.findByRole("combobox", { name: "Language" });
  await waitFor(() => expect(asked).toBe(1));
  expect(screen.queryByText(/Version/)).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByText(NOTICE)).toBeNull();
});

test("keeps quiet while the app restarts", async () => {
  open("/c/k1");
  await screen.findByText("v1.3.0");
  health = down;
  await comeBack();
  expect(asked).toBe(2);
  expect(screen.getByText("v1.3.0")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByText(NOTICE)).toBeNull();
});

test("a check in the background never asks for the access password", async () => {
  open("/c/k1");
  await screen.findByText("v1.3.0");
  health = () => json({ error: { code: "AUTH.PASSWORD_REQUIRED" } }, 401);
  await comeBack();
  expect(asked).toBe(2);
  expect(screen.queryByLabelText("Access password")).toBeNull();
  expect(screen.getByText("v1.3.0")).toBeTruthy();
});

function UnsavedEdit() {
  const { setDirty } = useUnsavedChanges();
  useEffect(() => setDirty(true), [setDirty]);
  return null;
}

test("asks before a reload would lose unsaved changes", async () => {
  const element = (
    <UnsavedChangesGate>
      <AppVersionContext value={{ version: "1.4.0", isOutdated: true }}>
        <UnsavedEdit />
        <UpdateNotice />
      </AppVersionContext>
    </UnsavedChangesGate>
  );
  render(<RouterProvider router={createMemoryRouter([{ path: "/", element }])} />);
  const reload = screen.getByRole("button", { name: "Reload page" });

  await userEvent.click(reload);
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(reloadPage).not.toHaveBeenCalled();

  await userEvent.click(reload);
  await userEvent.click(screen.getByRole("button", { name: "Discard" }));
  expect(reloadPage).toHaveBeenCalledOnce();
});
