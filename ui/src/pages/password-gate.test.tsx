import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { changeLocale } from "@/client/i18n";

const PASSWORD = `test ${crypto.randomUUID()}`;
const SESSION = crypto.randomUUID();
const API = "/api/session/password";

const json = (status: number, body: unknown, headers?: HeadersInit) =>
  new Response(JSON.stringify(body), { status, headers });
const fail = (status: number, code: string, headers?: HeadersInit) => json(status, { error: { code } }, headers);

let sessions: Set<string>;
let refusal: (() => Response) | undefined;
let logOutFails: boolean;

vi.stubGlobal("fetch", async (url: string, { method, body, headers }: RequestInit) => {
  const token = new Headers(headers).get("Authorization")?.replace("Bearer ", "") ?? "";
  if (url === API && method === "POST") {
    if (refusal) return refusal();
    if (JSON.parse(String(body)).password !== PASSWORD) return fail(401, "AUTH.PASSWORD_WRONG");
    sessions.add(SESSION);
    return json(200, { token: SESSION });
  }
  if (url === API && method === "DELETE") {
    if (logOutFails) throw new TypeError("offline");
    sessions.delete(token);
    return new Response(null, { status: 204 });
  }
  if (!sessions.has(token)) return fail(401, "AUTH.PASSWORD_REQUIRED");
  if (url === "/api/connections/k1" && method === "DELETE") return new Response(null, { status: 204 });
  if (url === "/api/connections/k1") return json(200, { id: "k1", server: "db.local", username: "ann" });
  return json(200, []);
});

async function open(url = "/") {
  vi.resetModules();
  history.replaceState(null, "", url);
  await import("@/client/i18n").then(({ changeLocale }) => changeLocale("en"));
  const { App } = await import("@/app");
  render(<App />);
}

const passwordField = () => screen.findByLabelText<HTMLInputElement>("Access password");

async function enter(password: string) {
  const field = await passwordField();
  await userEvent.clear(field);
  await userEvent.type(field, password);
  await userEvent.click(screen.getByRole("button", { name: "Continue" }));
}

beforeEach(async () => {
  localStorage.clear();
  sessionStorage.clear();
  sessions = new Set();
  refusal = undefined;
  logOutFails = false;
  await changeLocale("en");
});

test("asks for the password, then opens the page that was asked for", async () => {
  await open("/c/k1");
  await enter(PASSWORD);
  expect(await screen.findAllByRole("button", { name: "Log out" })).toBeTruthy();
  expect(location.pathname).toBe("/c/k1");
});

test("keeps only the session, and only in this tab", async () => {
  await open();
  await enter(PASSWORD);
  await screen.findByRole("button", { name: "Log out" });
  expect(Object.values({ ...sessionStorage })).toContain(SESSION);
  expect(JSON.stringify({ ...localStorage })).not.toContain(SESSION);
  expect(JSON.stringify([{ ...localStorage }, { ...sessionStorage }])).not.toContain(PASSWORD);
});

test("says when the password is empty, wrong or tried too often", async () => {
  await open();
  await passwordField();
  await userEvent.click(screen.getByRole("button", { name: "Continue" }));
  expect((await screen.findByRole("alert")).textContent).toBe("Enter the access password to continue.");

  await enter("wrong");
  await waitFor(() => expect(screen.getByRole("alert").textContent).toBe("The access password is not correct."));

  for (const [seconds, text] of [
    ["30", "30 seconds"],
    ["61", "2 minutes"],
  ]) {
    refusal = () => fail(429, "AUTH.TOO_MANY_ATTEMPTS", { "Retry-After": seconds! });
    await enter(PASSWORD);
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain(`Wait ${text}, then`));
  }
});

test("asks again when the session has ended", async () => {
  await open();
  await enter(PASSWORD);
  await screen.findByRole("button", { name: "Log out" });
  sessions.clear();
  await open();
  await passwordField();
  expect(Object.values({ ...sessionStorage })).not.toContain(SESSION);
});

test("logging out ends the session on the server", async () => {
  await open("/c/k1");
  await enter(PASSWORD);
  await userEvent.click((await screen.findAllByRole("button", { name: "Log out" }))[0]!);
  await passwordField();
  expect(sessions.size).toBe(0);
  expect(Object.values({ ...sessionStorage })).not.toContain(SESSION);
});

test("says when logging out did not reach the server", async () => {
  await open();
  await enter(PASSWORD);
  logOutFails = true;
  await userEvent.click(await screen.findByRole("button", { name: "Log out" }));
  expect((await screen.findByText("Could not log out. Please try again.")).textContent).toBeTruthy();
  expect(sessions.size).toBe(1);
});
