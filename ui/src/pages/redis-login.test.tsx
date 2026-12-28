import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import type { Profile } from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";
import { pickOption } from "@/test-select";

type Body = Record<string, unknown>;

const json = (status: number, body?: unknown) =>
  new Response(body === undefined ? null : JSON.stringify(body), { status });
const fail = (status: number, code: string) => json(status, { error: { code } });
const connection = {
  id: "r1",
  profileId: null,
  name: null,
  system: "redis",
  server: "cache.test",
  username: "",
  database: null as string | null,
  via: null,
  capabilities: { sql: false, schemas: false, structure: false, alter: false, keys: true },
};
const keyProfile: Profile = {
  id: "p1",
  name: "Staging",
  system: "postgresql",
  server: "db",
  username: "app",
  database: null,
  ssh: { host: "bastion", user: null, port: null, method: "key", path: "~/.ssh/work" },
  savesPasswords: true,
  hasPassword: true,
  hasSshSecret: true,
  isOpen: false,
};

let calls: { route: string; body: Body }[];
let replies: Record<string, (body: Body) => Response>;

vi.stubGlobal("fetch", async (url: string, { method, body: sent }: RequestInit) => {
  const route = `${method ?? "GET"} ${url.replace("/api", "")}`;
  const body = sent ? JSON.parse(String(sent)) : {};
  calls.push({ route, body });
  const reply = replies[route];
  if (!reply) throw new TypeError(`No reply for ${route}`);
  return reply(body);
});

const bodiesOf = (route: string) => calls.filter((call) => call.route === route).map(({ body }) => body);
const field = (name: string) => screen.getByLabelText<HTMLInputElement>(name);

beforeEach(async () => {
  localStorage.clear();
  sessionStorage.clear();
  await changeLocale("en");
  calls = [];
  replies = {
    "GET /profiles": () => json(200, []),
    "GET /ssh/hosts": () => json(200, []),
    "POST /connections": () => json(201, connection),
    "GET /connections/r1": () => json(200, connection),
    "POST /connections/r1/redis/0/keys/search": () => json(200, { keys: [], cursor: null }),
    "POST /connections/r1/redis/20/keys/search": () => json(200, { keys: [], cursor: null }),
  };
});

async function openForm() {
  history.replaceState(null, "", "/");
  render(<App />);
  await screen.findByLabelText("Profile name");
  await userEvent.click(field("Save this connection as a profile"));
}

test("logs in to Redis without a username, a password or a database", async () => {
  await openForm();
  await userEvent.type(field("Database (optional)"), "shop");
  await pickOption(screen.getByLabelText("System"), "Redis");
  expect(field("Database (optional)").value).toBe("");
  expect(field("Server").placeholder).toBe("localhost:6379");
  await userEvent.type(field("Server"), "cache.test");
  await userEvent.click(screen.getByRole("button", { name: "Log in" }));
  await waitFor(() => expect(location.pathname).toBe("/r/r1/0"));
  expect(bodiesOf("POST /connections")).toEqual([
    { system: "redis", server: "cache.test", username: "", password: "", database: null, ssh: null },
  ]);
  expect(JSON.parse(sessionStorage.getItem("lastLogin") ?? "")).toMatchObject({ system: "redis" });
});

test("the database is a number of any size, and the server decides whether it exists", async () => {
  await openForm();
  await pickOption(screen.getByLabelText("System"), "Redis");
  await userEvent.type(field("Database (optional)"), "-2x0");
  expect(field("Database (optional)").value).toBe("20");
  replies["POST /connections"] = () => fail(422, "CONNECTION.DATABASE_NOT_FOUND");
  await userEvent.click(screen.getByRole("button", { name: "Log in" }));
  expect((await screen.findByRole("alert")).textContent).toContain("This database does not exist.");
  expect(document.activeElement).toBe(field("Database (optional)"));

  replies["POST /connections"] = () => json(201, { ...connection, database: "20" });
  await userEvent.click(screen.getByRole("button", { name: "Log in" }));
  await waitFor(() => expect(location.pathname).toBe("/r/r1/20"));
});

test("a wrong passphrase in the form points at the passphrase", async () => {
  replies["GET /profiles"] = () => json(200, [keyProfile]);
  replies["POST /profiles/p1/connect"] = () => fail(422, "SSH.PASSPHRASE_WRONG");
  history.replaceState(null, "", "/");
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Connect to Staging" }));
  expect((await screen.findByRole("alert")).textContent).toContain("does not open the key");
  await waitFor(() => expect(document.activeElement).toBe(field("Key passphrase")));
});

test("a saved passphrase that is wrong can be typed again when the session ended", async () => {
  const isDown = () => fail(409, "CONNECTION.PASSWORD_NEEDED");
  replies["GET /profiles"] = () => json(200, [keyProfile]);
  replies["GET /connections/p1"] = isDown;
  replies["GET /connections/p1/databases"] = isDown;
  replies["POST /profiles/p1/connect"] = ({ sshSecret }) =>
    sshSecret === "right"
      ? json(201, { ...connection, id: "p1", system: "postgresql" })
      : fail(422, "SSH.PASSPHRASE_WRONG");
  history.replaceState(null, "", "/c/p1");
  render(<App />);
  const dialog = within(await screen.findByRole("alertdialog", { name: "Your session ended" }));
  await userEvent.click(await dialog.findByRole("button", { name: "Log in and go back" }));
  const passphrase = await dialog.findByLabelText("Key passphrase");
  expect(document.activeElement).toBe(passphrase);
  expect(dialog.getAllByRole("alert").map(({ textContent }) => textContent)).toEqual([
    "This passphrase does not open the key. Enter it again.",
  ]);
  expect(dialog.queryByLabelText("Password")).toBeNull();

  replies["GET /connections/p1"] = () =>
    json(200, { ...connection, id: "p1", system: "postgresql", capabilities: undefined });
  replies["GET /connections/p1/databases"] = () => json(200, [{ name: "shop" }]);
  await userEvent.type(passphrase, "right{Enter}");
  expect(await screen.findByRole("link", { name: "shop" })).toBeTruthy();
  expect(bodiesOf("POST /profiles/p1/connect")).toEqual([{}, { sshSecret: "right" }]);
});
