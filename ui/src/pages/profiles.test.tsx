import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import type { ConnectProfile, Profile, ProfileInput, RevealSecret } from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";
import { optionsOf, pickOption } from "@/test-select";

type Body = ProfileInput & ConnectProfile & RevealSecret;
type Call = { route: string; body: Body };
type Reply = (body: Body) => Response | Promise<Response>;

const json = (status: number, body?: unknown) =>
  new Response(body === undefined ? null : JSON.stringify(body), { status });
const fail = (status: number, code: string, extra = {}) => json(status, { error: { code, ...extra } });
const HOST_KEY = { host: "bastion", port: 22, algorithm: "ssh-ed25519", fingerprint: "SHA256:abc" };

const profile = (id: string, values: Partial<Profile> = {}): Profile => ({
  id,
  name: id,
  system: "postgresql",
  server: `${id}.local:5432`,
  username: `${id}-user`,
  database: null,
  ssh: null,
  savesPasswords: true,
  hasPassword: true,
  hasSshSecret: false,
  isOpen: false,
  ...values,
});
const connection = (id: string) => ({
  id,
  profileId: id,
  name: id,
  system: "postgresql",
  server: "s",
  username: "u",
  database: null,
  via: null,
});

let calls: Call[];
let replies: Record<string, Reply>;

vi.stubGlobal("fetch", async (url: string, { method, body: text }: RequestInit) => {
  const route = `${method} ${url.replace("/api", "")}`;
  const body = text ? JSON.parse(String(text)) : undefined;
  calls.push({ route, body });
  const reply = replies[route];
  if (!reply) throw new TypeError(`No reply for ${route}`);
  return reply(body);
});

const bodiesOf = (route: string) => calls.filter((call) => call.route === route).map(({ body }) => body);
const field = (name: string) => screen.getByLabelText<HTMLInputElement>(name);
const click = (name: string) => userEvent.click(screen.getByRole("button", { name }));
const formLogIn = () => userEvent.click(screen.getByRole("button", { name: /^(Log in|Open tunnel and log in)$/ }));

async function open(profiles: Profile[], url = "/") {
  replies["GET /profiles"] = () => json(200, profiles);
  history.replaceState(null, "", url);
  render(<App />);
  if (url === "/") await screen.findByLabelText("Profile name");
}

beforeEach(async () => {
  localStorage.clear();
  sessionStorage.clear();
  await changeLocale("en");
  calls = [];
  replies = {
    "GET /ssh/hosts": () => json(200, [{ alias: "staging", user: null, port: null, hostname: "10.0.0.1" }]),
    "POST /ssh/known-hosts": () => json(204),
    "POST /profiles": ({ name, savePasswords }) => json(201, profile("new", { name, savesPasswords: savePasswords })),
  };
  for (const id of ["one", "two", "new"]) {
    replies[`POST /profiles/${id}/connect`] = () => json(201, connection(id));
    replies[`POST /profiles/${id}/reveal`] = () => json(200, { value: `${id}-secret` });
    replies[`PUT /profiles/${id}`] = ({ name, savePasswords, connection: { server, username } }) =>
      json(200, profile(id, { name, server, username, savesPasswords: savePasswords, hasPassword: savePasswords }));
    replies[`DELETE /profiles/${id}`] = () => json(204);
    replies[`GET /connections/${id}`] = () => json(200, connection(id));
    replies[`GET /connections/${id}/databases`] = () => json(200, [{ name: "shop" }]);
  }
});

test("lists profiles and connects one that has all it needs, without sending a password", async () => {
  await open([profile("one"), profile("two", { savesPasswords: false, hasPassword: false })]);
  expect(screen.queryByRole("button", { name: "Connect to two" })).toBeNull();
  await click("Connect to one");
  await waitFor(() => expect(location.pathname).toBe("/c/one"));
  expect(bodiesOf("POST /profiles/one/connect")).toEqual([{}]);
});

test("shows a saved password only when asked and forgets it on Hide", async () => {
  await open([profile("one")]);
  expect(field("Password").value).toBe("••••••••");
  expect(field("Password").type).toBe("password");
  expect(bodiesOf("POST /profiles/one/reveal")).toEqual([]);

  await click("Show password");
  await waitFor(() => expect(field("Password").value).toBe("one-secret"));
  expect(field("Password").type).toBe("text");
  expect(bodiesOf("POST /profiles/one/reveal")).toEqual([{ field: "password" }]);

  await click("Hide password");
  expect(field("Password").value).toBe("••••••••");
  expect(JSON.stringify({ ...localStorage, ...sessionStorage })).not.toContain("one-secret");
});

test("saying nothing about the password keeps it, even after looking at it", async () => {
  await open([profile("one")]);
  await click("Show password");
  await waitFor(() => expect(field("Password").value).toBe("one-secret"));
  await userEvent.type(field("Profile name"), " EU");
  await click("Save changes");
  expect(await screen.findByText("Changes saved")).toBeTruthy();
  const saved = bodiesOf("PUT /profiles/one")[0]!;
  expect(saved.name).toBe("one EU");
  expect(saved.connection).not.toHaveProperty("password");
});

test("typing over a hidden password replaces it, clearing it erases it", async () => {
  await open([profile("one")]);
  await userEvent.type(field("Password"), "fresh");
  expect(field("Password").value).toBe("fresh");
  await click("Save changes");
  await screen.findByText("Changes saved");
  expect(field("Password").value).toBe("••••••••");
  await userEvent.clear(field("Password"));
  await click("Save changes");
  await waitFor(() => expect(bodiesOf("PUT /profiles/one")).toHaveLength(2));
  expect(bodiesOf("PUT /profiles/one").map(({ connection }) => connection.password)).toEqual(["fresh", ""]);
});

test("says so when a saved password cannot be shown", async () => {
  await open([profile("one")]);
  replies["POST /profiles/one/reveal"] = () => fail(500, "STORE.UNREADABLE");
  await click("Show password");
  expect((await screen.findByRole("alert")).textContent).toContain("could not be decrypted");
  expect(field("Password").value).toBe("••••••••");
});

test("changing profile hides the password again", async () => {
  await open([profile("one"), profile("two")]);
  await click("Show password");
  await waitFor(() => expect(field("Password").value).toBe("one-secret"));
  await userEvent.click(screen.getByRole("button", { name: /^two\s*PostgreSQL/ }));
  expect(field("Username").value).toBe("two-user");
  expect(field("Password").value).toBe("••••••••");
  expect(field("Password").type).toBe("password");
});

test("logging in after an edit saves the profile first", async () => {
  await open([profile("one")]);
  await userEvent.clear(field("Username"));
  await userEvent.type(field("Username"), "bob");
  await formLogIn();
  await waitFor(() => expect(location.pathname).toBe("/c/one"));
  expect(calls.map(({ route }) => route).filter((route) => /^(PUT|POST)/.test(route))).toEqual([
    "PUT /profiles/one",
    "POST /profiles/one/connect",
  ]);
});

test("turning off Save passwords still logs in with the saved one", async () => {
  await open([profile("one")]);
  await userEvent.click(screen.getByLabelText(/^Save passwords/));
  await formLogIn();
  await waitFor(() => expect(location.pathname).toBe("/c/one"));
  expect(bodiesOf("PUT /profiles/one")[0]!.savePasswords).toBe(false);
  expect(bodiesOf("POST /profiles/one/connect")).toEqual([{ password: "one-secret" }]);
});

test("a new connection becomes one profile, even when the first try fails", async () => {
  await open([]);
  replies["POST /profiles/new/connect"] = () => fail(422, "CONNECTION.LOGIN_FAILED");
  await userEvent.type(field("Username"), "ann");
  await userEvent.type(field("Password"), "wrong");
  await formLogIn();
  await waitFor(() => expect(document.activeElement).toBe(field("Password")));
  expect(screen.getByRole("alert").textContent).toContain("not correct");
  expect(field("Password").value).toBe("wrong");

  replies["POST /profiles/new/connect"] = () => json(201, connection("new"));
  await userEvent.type(field("Password"), "-no");
  await formLogIn();
  await waitFor(() => expect(location.pathname).toBe("/c/new"));
  expect(bodiesOf("POST /profiles")).toHaveLength(1);
  expect(bodiesOf("PUT /profiles/new")[0]!.connection.password).toBe("wrong-no");
});

test("deletes a profile only after asking", async () => {
  await open([profile("one")]);
  expect(screen.getByRole("button", { name: /^one\s*PostgreSQL/ })).toBeTruthy();
  await click("Delete profile");
  await click("Keep");
  expect(bodiesOf("DELETE /profiles/one")).toHaveLength(0);
  await click("Delete profile");
  await click("Delete");
  expect(await screen.findByText("Profile deleted")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /^one\s*PostgreSQL/ })).toBeNull();
  expect(field("Username").value).toBe("");
});

test("fills in SSH from the config, and takes a host typed by hand", async () => {
  await open([]);
  await userEvent.type(field("Username"), "ann");
  await click("Through SSH");
  await waitFor(async () => expect(await optionsOf(field("SSH host"))).toContain("staging"));
  await formLogIn();
  expect(screen.getByRole("alert").textContent).toBe("Enter an SSH host.");

  await pickOption(field("SSH host"), "Other host…");
  await userEvent.type(field("Host name or address"), "bastion");
  await userEvent.type(field("SSH port (optional)"), "7a0b000");
  expect(field("SSH port (optional)").value).toBe("70000");
  expect(screen.getByRole("alert").textContent).toBe("The port must be from 1 to 65535.");
  await userEvent.clear(field("SSH port (optional)"));
  await userEvent.type(field("SSH port (optional)"), "2222");
  await pickOption(field("Sign in with"), "Another key");
  await userEvent.type(field("Path to the key"), "~/.ssh/work");
  await formLogIn();
  await waitFor(() => expect(location.pathname).toBe("/c/new"));
  expect(bodiesOf("POST /profiles")[0]!.connection.ssh).toEqual({
    host: "bastion",
    port: 2222,
    signIn: { method: "key", path: "~/.ssh/work", passphrase: "" },
  });
});

test("asks before trusting an unknown SSH host, then connects by itself", async () => {
  const known = replies["POST /profiles/one/connect"]!;
  replies["POST /profiles/one/connect"] = () => fail(409, "SSH.HOST_UNKNOWN", { hostKey: HOST_KEY });
  await open([profile("one", { ssh: { host: "bastion", user: null, port: null, method: "config", path: null } })]);
  await formLogIn();
  const dialog = await screen.findByRole("alertdialog");
  expect(dialog.textContent).toContain("SHA256:abc");
  await userEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(bodiesOf("POST /ssh/known-hosts")).toEqual([]);

  await formLogIn();
  replies["POST /ssh/known-hosts"] = () => {
    replies["POST /profiles/one/connect"] = known;
    return json(204);
  };
  await userEvent.click(await screen.findByRole("button", { name: "Trust and connect" }));
  await waitFor(() => expect(location.pathname).toBe("/c/one"));
  expect(bodiesOf("POST /ssh/known-hosts")).toEqual([{ host: "bastion", port: 22, fingerprint: "SHA256:abc" }]);
});

test("asks about the host key again when the app no longer remembers offering it", async () => {
  const known = replies["POST /profiles/one/connect"]!;
  let offered = HOST_KEY;
  replies["POST /profiles/one/connect"] = () => fail(409, "SSH.HOST_UNKNOWN", { hostKey: offered });
  replies["POST /ssh/known-hosts"] = () => {
    offered = { ...HOST_KEY, fingerprint: "SHA256:again" };
    return fail(409, "SSH.HOST_NOT_OFFERED");
  };
  await open([profile("one", { ssh: { host: "bastion", user: null, port: null, method: "config", path: null } })]);
  await formLogIn();
  await userEvent.click(await screen.findByRole("button", { name: "Trust and connect" }));
  expect(await screen.findByText("SHA256:again")).toBeTruthy();
  expect(location.pathname).toBe("/");

  replies["POST /ssh/known-hosts"] = () => {
    replies["POST /profiles/one/connect"] = known;
    return json(204);
  };
  await userEvent.click(screen.getByRole("button", { name: "Trust and connect" }));
  await waitFor(() => expect(location.pathname).toBe("/c/one"));
  expect(bodiesOf("POST /ssh/known-hosts")[1]).toMatchObject({ fingerprint: "SHA256:again" });
});

test("a key file that cannot be read shows at its path", async () => {
  replies["POST /profiles/one/connect"] = () => fail(422, "SSH.KEY_UNREADABLE");
  const ssh = { host: "bastion", user: null, port: null, method: "key", path: "~/.ssh/gone" } as const;
  await open([profile("one", { ssh })]);
  await formLogIn();
  expect((await screen.findByRole("alert")).textContent).toContain("could not be read");
  expect(document.activeElement).toBe(field("Path to the key"));
});

test("a changed SSH host key is an error with no way around it", async () => {
  replies["POST /profiles/one/connect"] = () => fail(409, "SSH.HOST_CHANGED", { hostKey: HOST_KEY });
  await open([profile("one", { ssh: { host: "bastion", user: null, port: null, method: "config", path: null } })]);
  await formLogIn();
  expect((await screen.findByRole("alert")).textContent).toContain("has changed");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.queryByRole("button", { name: "Trust and connect" })).toBeNull();
});

test("asks for the password when the session ended, then goes on in the same place", async () => {
  const asking = profile("one", { savesPasswords: false, hasPassword: false });
  const databases = replies["GET /connections/one/databases"]!;
  const isDown = () => fail(409, "CONNECTION.PASSWORD_NEEDED");
  replies["GET /connections/one"] = isDown;
  replies["GET /connections/one/databases"] = isDown;
  await open([asking], "/c/one");
  const dialog = await screen.findByRole("alertdialog", { name: "Your session ended" });
  replies["POST /profiles/one/connect"] = () => fail(422, "CONNECTION.LOGIN_FAILED");
  await userEvent.type(await within(dialog).findByLabelText("Password"), "s3cret");
  await userEvent.click(within(dialog).getByLabelText(/^Save password/));
  await userEvent.click(within(dialog).getByRole("button", { name: "Log in and go back" }));
  expect((await within(dialog).findByRole("alert")).textContent).toContain("not correct");
  expect(bodiesOf("PUT /profiles/one")).toHaveLength(0);

  replies["POST /profiles/one/connect"] = () => json(201, connection("one"));
  replies["GET /connections/one"] = () => json(200, connection("one"));
  replies["GET /connections/one/databases"] = databases;
  await userEvent.click(within(dialog).getByRole("button", { name: "Log in and go back" }));
  expect(await screen.findByRole("link", { name: "shop" })).toBeTruthy();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(location.pathname).toBe("/c/one");
  expect(bodiesOf("POST /profiles/one/connect").at(-1)).toEqual({ password: "s3cret" });
  expect(bodiesOf("PUT /profiles/one")[0]).toMatchObject({ savePasswords: true, connection: { password: "s3cret" } });
});

test("shows Reconnecting only when the server needs more than a second", async () => {
  let answer: (response: Response) => void = () => {};
  replies["GET /connections/one"] = () => new Promise((resolve) => (answer = resolve));
  await open([profile("one")], "/c/one");
  await screen.findByRole("link", { name: "shop" });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(await screen.findByRole("alertdialog", { name: "Reconnecting" }, { timeout: 2000 })).toBeTruthy();
  await act(async () => answer(json(200, connection("one"))));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
});

const openUnreadable = async () => {
  history.replaceState(null, "", "/");
  replies["GET /profiles"] = () => fail(500, "STORE.UNREADABLE");
  replies["POST /connections"] = () => json(201, { ...connection("one"), profileId: null });
  render(<App />);
  expect((await screen.findByRole("alert")).textContent).toContain("Put the right master.key back");
};

test("profiles that cannot be decrypted do not stop a login that saves nothing", async () => {
  await openUnreadable();
  expect(screen.queryByLabelText("Save this connection as a profile")).toBeNull();
  expect(screen.queryByRole("button", { name: "Save only" })).toBeNull();
  await userEvent.type(field("Username"), "ann");
  await formLogIn();
  await waitFor(() => expect(location.pathname).toBe("/c/one"));
  expect(bodiesOf("POST /connections")).toHaveLength(1);
  expect(bodiesOf("POST /profiles")).toHaveLength(0);
});

test("Start over asks first, then gives an empty list and keeps what was typed", async () => {
  replies["POST /profiles/reset"] = () => {
    replies["GET /profiles"] = () => new Promise((resolve) => setTimeout(() => resolve(json(200, [])), 50));
    return json(204);
  };
  await openUnreadable();
  await userEvent.type(field("Username"), "ann");
  await click("Start over");
  const dialog = await screen.findByRole("alertdialog");
  expect(dialog.textContent).toContain("The old file is not deleted");
  await userEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(bodiesOf("POST /profiles/reset")).toHaveLength(0);

  await click("Start over");
  await userEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Start over" }));
  expect(await screen.findByText("No saved connections yet.")).toBeTruthy();
  expect(bodiesOf("POST /profiles/reset")).toHaveLength(1);
  expect(field("Username").value).toBe("ann");
  expect(screen.getByLabelText("Save this connection as a profile")).toBeTruthy();
});

test("a store that became readable again is loaded instead of reset", async () => {
  await openUnreadable();
  replies["POST /profiles/reset"] = () => {
    replies["GET /profiles"] = () => json(200, [profile("one")]);
    return fail(409, "STORE.READABLE");
  };
  await click("Start over");
  await userEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Start over" }));
  expect(await screen.findByRole("button", { name: "Connect to one" })).toBeTruthy();
});
