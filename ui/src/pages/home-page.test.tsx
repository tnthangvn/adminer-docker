import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { changeLocale } from "@/client/i18n";
import { AppProviders } from "@/client/providers/app-providers";
import { HomePage } from "@/pages/home-page";

const fetchMock = vi.fn<typeof fetch>();
vi.stubGlobal("fetch", fetchMock);

const respond = (status: number, body: unknown) => new Response(JSON.stringify(body), { status });
const healthy = () => respond(200, { version: "1.2.3" });

const renderPage = () =>
  render(
    <AppProviders>
      <HomePage />
    </AppProviders>,
  );

beforeEach(async () => {
  fetchMock.mockReset();
  localStorage.clear();
  await changeLocale("en");
});

test("shows loading, then the version from the API", async () => {
  fetchMock.mockResolvedValue(healthy());
  renderPage();
  expect(screen.getByRole("status").textContent).toBe("Loading…");
  expect(await screen.findByText("Version 1.2.3")).toBeTruthy();
  expect(screen.getByRole("heading").textContent).toBe("The app is running");
});

test("tells how to open the app when the access token is missing", async () => {
  fetchMock.mockResolvedValue(respond(401, { error: { code: "AUTH.TOKEN_REQUIRED" } }));
  renderPage();
  expect((await screen.findByRole("alert")).textContent).toContain("open the link it printed");
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
});

test("recovers with Try again after the app was unreachable", async () => {
  fetchMock.mockRejectedValueOnce(new TypeError("Failed to fetch")).mockResolvedValueOnce(healthy());
  renderPage();
  expect((await screen.findByRole("alert")).textContent).toContain("The app is not responding");
  await userEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("Version 1.2.3")).toBeTruthy();
});

test.each([
  ["an unknown code", () => respond(500, { error: { code: "SOMETHING.NEW" } })],
  ["a body that is not JSON", () => new Response("Bad gateway", { status: 502 })],
])("shows a plain message for %s", async (_, response) => {
  fetchMock.mockResolvedValue(response());
  renderPage();
  expect((await screen.findByRole("alert")).textContent).toContain("Something went wrong. Please try again.");
});

test("switches language and theme", async () => {
  fetchMock.mockResolvedValue(healthy());
  renderPage();
  await userEvent.selectOptions(screen.getByRole("combobox", { name: "Language" }), "Tiếng Việt");
  expect(await screen.findByText("Phiên bản 1.2.3")).toBeTruthy();

  const dark = screen.getByRole("button", { name: "Giao diện tối" });
  await userEvent.click(dark);
  expect(dark.getAttribute("aria-pressed")).toBe("true");
  expect(document.documentElement.classList.contains("dark")).toBe(true);
});
