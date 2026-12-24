import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import { changeLocale } from "@/client/i18n";

let sent: unknown[];
let refusal: string;

const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status });

vi.stubGlobal("fetch", async (url: string, { method = "GET", body }: RequestInit) => {
  if (method === "GET") return json(200, []);
  if (url !== "/api/connections") throw new TypeError(`No reply for ${method} ${url}`);
  sent.push(JSON.parse(String(body)));
  return json(422, { error: { code: refusal } });
});

const field = (name: string) => screen.getByLabelText<HTMLInputElement>(name);
const logIn = () => userEvent.click(screen.getByRole("button", { name: "Log in" }));

beforeEach(async () => {
  localStorage.clear();
  sessionStorage.clear();
  await changeLocale("en");
  sent = [];
  refusal = "CONNECTION.FILE_NOT_FOUND";
  history.replaceState(null, "", "/");
  render(<App />);
  await screen.findByLabelText("Profile name");
  await userEvent.click(field("Save this connection as a profile"));
});

test("SQLite asks for a file and nothing else, and sends nothing typed before", async () => {
  await userEvent.type(field("Server"), "db.test");
  await userEvent.type(field("Username"), "ann");
  await userEvent.type(field("Password"), "typed-before");
  await userEvent.type(field("Database (optional)"), "port");
  await userEvent.click(screen.getByRole("button", { name: "Through SSH" }));
  await userEvent.selectOptions(field("System"), "SQLite");

  expect(field("Database file").value).toBe("");
  for (const name of ["Username", "Password", "Database (optional)"]) expect(screen.queryByLabelText(name)).toBeNull();
  expect(screen.queryByRole("button", { name: "Through SSH" })).toBeNull();

  await logIn();
  expect(screen.getByText("Enter the path of the file.")).toBeTruthy();
  expect(document.activeElement).toBe(field("Database file"));
  expect(sent).toEqual([]);

  await userEvent.type(field("Database file"), "boats.db");
  await logIn();
  expect(screen.getByText("Enter the full path, starting with / or ~/.")).toBeTruthy();
  expect(sent).toEqual([]);

  await userEvent.clear(field("Database file"));
  await userEvent.type(field("Database file"), "~/boats.db");
  await logIn();
  expect(await screen.findByText("This file does not exist. Check the path.")).toBeTruthy();
  expect(sent).toEqual([
    { system: "sqlite", server: "~/boats.db", username: "", password: "", database: null, ssh: null },
  ]);
  expect(field("Database file").getAttribute("aria-invalid")).toBe("true");
});

test.each([
  ["CONNECTION.FILE_NOT_A_DATABASE", "This file is not an SQLite database."],
  ["CONNECTION.FILE_NOT_ALLOWED", /cannot be opened over the network.*--sqlite-folder/],
])("%s is shown at the file too", async (code, text) => {
  refusal = code;
  await userEvent.selectOptions(field("System"), "SQLite");
  await userEvent.type(field("Database file"), "/tmp/notes.txt");
  await logIn();
  await waitFor(() => expect(field("Database file").getAttribute("aria-invalid")).toBe("true"));
  expect(screen.getByText(text)).toBeTruthy();
});

test("MySQL suggests its port, starts empty and needs a username, and going back finds what was typed", async () => {
  await userEvent.type(field("Server"), "db.test");
  await userEvent.type(field("Username"), "app");
  await userEvent.type(field("Password"), "s3cret");
  await userEvent.selectOptions(field("System"), "MySQL");
  expect(field("Server").placeholder).toBe("localhost:3306");
  expect(field("Server").value).toBe("");
  await userEvent.selectOptions(field("System"), "PostgreSQL");
  expect([field("Server").value, field("Username").value, field("Password").value]).toEqual(["db.test", "app", ""]);
  await userEvent.selectOptions(field("System"), "MySQL");
  await logIn();
  expect(screen.getByText("Enter a username.")).toBeTruthy();
  expect(sent).toEqual([]);
});
