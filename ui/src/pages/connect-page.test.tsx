import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import { changeLocale } from "@/client/i18n";

const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status });
const connected = ({ database } = { database: null as string | null }) =>
  json(201, { id: "k1", system: "postgresql", server: "db.local:5432", username: "ann", database });
const failed = (code: string, message?: string) => () => json(400, { error: { code, message } });

const openConnection = vi.fn<(body: { database: string | null }) => Response | Promise<Response>>();
vi.stubGlobal("fetch", async (url: string, { method, body }: RequestInit) => {
  if (method === "POST" && url === "/api/connections") return openConnection(JSON.parse(String(body)));
  if (url === "/api/connections/k1") return json(200, { id: "k1", server: "db.local:5432", username: "ann" });
  if (url.endsWith("/schemas")) return json(200, [{ name: "public", tableCount: 0, isDefault: true }]);
  return json(200, []);
});

const field = (name: string) => screen.getByLabelText<HTMLInputElement>(name);
const logIn = () => userEvent.click(screen.getByRole("button", { name: "Log in" }));

async function fill() {
  await userEvent.type(field("Server"), " db.local ");
  await userEvent.type(field("Username"), "ann ");
  await userEvent.type(field("Password"), " s3cret ");
}

beforeEach(async () => {
  openConnection.mockReset().mockImplementation(connected);
  localStorage.clear();
  sessionStorage.clear();
  await changeLocale("en");
  history.replaceState(null, "", "/");
  render(<App />);
  await userEvent.click(await screen.findByLabelText("Save this connection as a profile"));
});

test("sends trimmed details, the password untouched, and asks for a database", async () => {
  await fill();
  await logIn();
  await waitFor(() => expect(location.pathname).toBe("/c/k1"));
  expect(openConnection).toHaveBeenCalledExactlyOnceWith({
    system: "postgresql",
    server: "db.local",
    username: "ann",
    password: " s3cret ",
    database: null,
    ssh: null,
  });
});

test("a chosen database goes straight to its tables", async () => {
  await userEvent.type(field("Username"), "ann");
  await userEvent.type(field("Database (optional)"), "shop");
  await logIn();
  await waitFor(() => expect(location.pathname).toBe("/c/k1/shop/public"));
  expect(openConnection.mock.calls[0]![0]).toMatchObject({ server: "", password: "", database: "shop" });
});

test("needs a username before it connects", async () => {
  await userEvent.type(field("Username"), "  ");
  await logIn();
  expect(screen.getByRole("alert").textContent).toBe("Enter a username.");
  expect(document.activeElement).toBe(field("Username"));
  expect(openConnection).not.toHaveBeenCalled();
});

test.each([
  ["CONNECTION.UNREACHABLE", "Server"],
  ["CONNECTION.TIMED_OUT", "Server"],
  ["CONNECTION.LOGIN_FAILED", "Password"],
  ["CONNECTION.DATABASE_NOT_FOUND", "Database (optional)"],
])("%s shows at the %s field, focuses it and keeps what was typed", async (code, name) => {
  openConnection.mockImplementation(failed(code, "message from the database"));
  await fill();
  await logIn();
  expect((await screen.findByRole("alert")).textContent).toContain("message from the database");
  expect(field(name).getAttribute("aria-invalid")).toBe("true");
  expect(document.activeElement).toBe(field(name));
  expect(field("Password").value).toBe(" s3cret ");
  expect(field("Server").value).toBe(" db.local ");
});

test("an error that belongs to no field shows on the form", async () => {
  openConnection.mockImplementation(failed("INTERNAL.UNEXPECTED"));
  await fill();
  await logIn();
  expect((await screen.findByRole("alert")).textContent).toBe("Something went wrong. Please try again.");
});

test("cannot be sent twice while it is connecting", async () => {
  let finish: (response: Response) => void = () => {};
  openConnection.mockReturnValue(new Promise((resolve) => (finish = resolve)));
  await fill();
  await logIn();
  await userEvent.click(await screen.findByRole("button", { name: "Connecting…" }));
  await userEvent.type(field("Password"), "{Enter}");
  expect(openConnection).toHaveBeenCalledOnce();
  finish(connected());
  await waitFor(() => expect(location.pathname).toBe("/c/k1"));
});

test("shows and hides the password", async () => {
  await userEvent.click(screen.getByRole("button", { name: "Show password" }));
  expect(field("Password").type).toBe("text");
  await userEvent.click(screen.getByRole("button", { name: "Hide password" }));
  expect(field("Password").type).toBe("password");
});

test("remembers the server and username for this tab, never the password", async () => {
  await fill();
  await logIn();
  await userEvent.click(await screen.findByRole("button", { name: "Log out" }));
  await screen.findByLabelText("Server");
  expect(location.pathname).toBe("/");
  expect([field("Server").value, field("Username").value, field("Password").value]).toEqual(["db.local", "ann", ""]);
  expect(JSON.stringify({ ...localStorage, ...sessionStorage })).not.toContain("s3cret");
});
