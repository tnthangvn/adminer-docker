import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import type { RedisEntry, RedisKey } from "@/client/api/redis";
import { changeLocale } from "@/client/i18n";
import { openList, pickOption } from "@/test-select";

const BASE = "/connections/r1/redis";
type Reply = (body: Record<string, unknown>) => Response;

const json = (status: number, body?: unknown) =>
  new Response(body === undefined ? null : JSON.stringify(body), { status });
const fail = (status: number, code: string, message: string | null = null) =>
  json(status, { error: { code, message } });
const text = (value: string) => ({ text: value, encoding: "utf8" as const });
const key = (name: string, values: Partial<RedisKey> = {}): RedisKey => ({
  key: text(name),
  type: "string",
  ttlMs: null,
  bytes: 64,
  ...values,
});
const entry = (value: string, values: Partial<RedisEntry> = {}): RedisEntry => ({
  field: null,
  value: text(value),
  score: null,
  id: null,
  truncated: false,
  ...values,
});
const connection = {
  id: "r1",
  profileId: null,
  name: null,
  system: "redis",
  server: "cache.test:6379",
  username: "",
  database: "0",
  via: null,
  capabilities: { sql: false, schemas: false, structure: false, alter: false, keys: true },
};

let calls: { route: string; body: Record<string, unknown> }[];
let replies: Record<string, Reply>;

vi.stubGlobal("fetch", async (url: string, { method, body: sent }: RequestInit) => {
  const route = `${method ?? "GET"} ${url.replace("/api", "")}`;
  const body = sent ? JSON.parse(String(sent)) : {};
  calls.push({ route, body });
  const reply = replies[route];
  if (!reply) throw new TypeError(`No reply for ${route}`);
  return reply(body);
});

const bodiesOf = (route: string) => calls.filter((call) => call.route === route).map(({ body }) => body);
const click = (name: string | RegExp) => userEvent.click(screen.getByRole("button", { name }));
const holds = (item: RedisKey, entries: RedisEntry[], values = {}) => {
  replies[`POST ${BASE}/0/keys/get`] = () =>
    json(200, { key: item, length: entries.length, entries, cursor: null, ...values });
};
const lists = (...keys: RedisKey[]) => {
  replies[`POST ${BASE}/0/keys/search`] = () => json(200, { keys, cursor: null });
};

async function open(url = "/r/r1/0") {
  history.replaceState(null, "", url);
  render(<App />);
}

async function openKey(item: RedisKey, entries: RedisEntry[], values = {}) {
  lists(item);
  holds(item, entries, values);
  await open(`/r/r1/0?key=${encodeURIComponent(`${item.key.encoding}:${item.key.text}`)}`);
  const panel = await screen.findByRole("complementary");
  await within(panel).findByRole("button", { name: "Rename" });
  return within(panel);
}

beforeEach(async () => {
  localStorage.clear();
  sessionStorage.clear();
  await changeLocale("en");
  calls = [];
  replies = {
    "GET /connections/r1": () => json(200, connection),
    [`GET ${BASE}`]: () =>
      json(200, {
        databases: [
          { index: 0, keys: 1204 },
          { index: 1, keys: 0 },
          { index: 17, keys: null },
        ],
        version: "7.4.1",
        usedMemoryBytes: 2048,
      }),
    [`PATCH ${BASE}/0/keys/entries`]: () => json(200, { affected: 1 }),
    [`POST ${BASE}/0/keys/delete`]: ({ keys }) => json(200, { affected: (keys as unknown[]).length }),
    [`POST ${BASE}/0/keys/rename`]: () => json(204),
    [`POST ${BASE}/0/keys/expire`]: () => json(204),
    [`POST ${BASE}/0/keys/set`]: () => json(204),
  };
  lists(key("cart:1"), key("cart:2", { type: "hash" }), key("motd", { ttlMs: 90_000 }));
});

test("lists every database the server has and opens one", async () => {
  await open("/r/r1");
  const link = await screen.findByRole("link", { name: /Database 0/ });
  expect(link.textContent).toContain("1,204 keys");
  expect(screen.getByRole("link", { name: /Database 1\s*Empty/ })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Database 17" })).toBeTruthy();
  await userEvent.click(link);
  expect(await screen.findByRole("link", { name: "motd" })).toBeTruthy();
});

test("a Redis connection only has the screens it can use", async () => {
  await open("/c/r1/shop/public");
  await waitFor(() => expect(location.pathname).toBe("/r/r1"));
  await userEvent.click(await screen.findByRole("link", { name: /Database 0/ }));
  const menu = await screen.findByRole("navigation");
  expect(
    within(menu)
      .getAllByRole("link")
      .map((link) => link.textContent),
  ).toEqual(["Databases", "Keys", "Command"]);
});

test("groups keys by prefix, and remembers when that is turned off", async () => {
  await open();
  const group = await screen.findByRole("button", { name: /^cart:\s*2 keys/ });
  expect(screen.queryByRole("link", { name: "cart:1" })).toBeNull();
  await userEvent.click(group);
  expect(screen.getByRole("link", { name: "cart:1" }).textContent).toBe("1");
  await click("Group by prefix");
  expect(screen.queryByRole("button", { name: /^cart:/ })).toBeNull();
  expect(screen.getByRole("link", { name: "cart:1" }).textContent).toBe("cart:1");
  expect(localStorage.getItem("redisGrouping")).toBe("off");
});

test("searches only when asked, and sends a glob as it was typed", async () => {
  await open();
  await screen.findByRole("link", { name: "motd" });
  const input = screen.getByRole("searchbox", { name: "Search keys" });
  await userEvent.type(input, "cart");
  expect(bodiesOf(`POST ${BASE}/0/keys/search`)).toHaveLength(1);
  await userEvent.type(input, "{Enter}");
  await userEvent.clear(screen.getByRole("searchbox", { name: "Search keys" }));
  await userEvent.type(screen.getByRole("searchbox", { name: "Search keys" }), "user:?");
  await click("Search");
  await pickOption(screen.getByRole("combobox", { name: "Type of key" }), "sorted set");
  await waitFor(() =>
    expect(bodiesOf(`POST ${BASE}/0/keys/search`)).toEqual(
      [
        { match: "", type: null },
        { match: "*cart*", type: null },
        { match: "user:?", type: null },
        { match: "user:?", type: "zset" },
      ].map((search) => ({ ...search, cursor: null, limit: 200 })),
    ),
  );
});

test("clearing the search and choosing a type right away keeps both changes", async () => {
  replies[`POST ${BASE}/0/keys/search`] = ({ type }) => json(200, { keys: type ? [key("top")] : [], cursor: null });
  await open("/r/r1/0?search=nothing");
  const clear = await screen.findByRole("button", { name: "Clear the search" });
  const list = await openList(screen.getByRole("combobox", { name: "Type of key" }));
  const sortedSet = within(list).getByRole("option", { name: "sorted set" });
  act(() => {
    clear.click();
    sortedSet.click();
  });
  await screen.findByRole("link", { name: "top" });
  expect(bodiesOf(`POST ${BASE}/0/keys/search`).at(-1)).toMatchObject({ match: "", type: "zset" });
});

test("loads more keys with the cursor, even when a page came back empty", async () => {
  replies[`POST ${BASE}/0/keys/search`] = ({ cursor }) =>
    cursor === null
      ? json(200, { keys: [], cursor: "7" })
      : json(
          200,
          cursor === "7" ? { keys: [key("late")], cursor: "9" } : { keys: [key("late"), key("last")], cursor: null },
        );
  await open();
  await userEvent.click(await screen.findByRole("button", { name: "Keep searching" }));
  expect(await screen.findByRole("link", { name: "late" })).toBeTruthy();
  await click("Load more");
  expect(await screen.findByRole("link", { name: "last" })).toBeTruthy();
  expect(screen.getAllByRole("link", { name: "late" })).toHaveLength(1);
  expect(screen.getByText("2 keys")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
});

test("deletes a whole group after asking", async () => {
  await open();
  await userEvent.click(await screen.findByRole("checkbox", { name: "Select every loaded key under cart:" }));
  await click("Delete…");
  const dialog = await screen.findByRole("alertdialog", { name: "Delete 2 keys?" });
  expect(dialog.textContent).toContain("cart:2");
  expect(bodiesOf(`POST ${BASE}/0/keys/delete`)).toEqual([]);
  await userEvent.click(within(dialog).getByRole("button", { name: "Delete 2 keys" }));
  expect(await screen.findByText("Deleted 2 keys")).toBeTruthy();
  expect(bodiesOf(`POST ${BASE}/0/keys/delete`)).toEqual([{ keys: [text("cart:1"), text("cart:2")] }]);
  expect(screen.queryByRole("button", { name: /^cart:/ })).toBeNull();
  expect(screen.getByRole("link", { name: "motd" })).toBeTruthy();
});

test("edits a string without trimming it", async () => {
  const panel = await openKey(key("motd"), [entry("hello")]);
  await userEvent.click(panel.getByRole("button", { name: "Edit hello" }));
  const input = panel.getByLabelText("Value");
  await userEvent.clear(input);
  await userEvent.type(input, " a{Enter}b ");
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  expect(await panel.findByText("Saved")).toBeTruthy();
  expect(bodiesOf(`PATCH ${BASE}/0/keys/entries`)).toEqual([
    { key: text("motd"), original: [entry("hello")], put: [entry(" a\nb ")], remove: [] },
  ]);
  expect(panel.queryByRole("button", { name: "Add item" })).toBeNull();
});

test("adds a hash field, but never over one the key already has", async () => {
  const panel = await openKey(key("cart:1", { type: "hash" }), [entry("Ann", { field: text("owner") })]);
  replies[`PATCH ${BASE}/0/keys/entries`] = () => fail(409, "KEY.FIELD_EXISTS");
  await userEvent.click(panel.getByRole("button", { name: "Add item" }));
  await userEvent.type(panel.getByLabelText("Field"), "note");
  await userEvent.type(panel.getByLabelText("Value"), "x");
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  expect((await panel.findByRole("alert")).textContent).toBe("This key already has this item, so nothing was saved.");
  await waitFor(() => expect(document.activeElement).toBe(panel.getByLabelText("Field")));
  expect(panel.getByLabelText("Field").getAttribute("aria-invalid")).toBe("true");
  await userEvent.type(panel.getByLabelText("Field"), "2");
  expect(panel.queryByRole("alert")).toBeNull();
  replies[`PATCH ${BASE}/0/keys/entries`] = () => json(200, { affected: 1 });
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  await panel.findByText("Saved");
  expect(bodiesOf(`PATCH ${BASE}/0/keys/entries`).at(-1)).toEqual({
    key: text("cart:1"),
    put: [],
    add: [entry("x", { field: text("note2") })],
    remove: [],
  });
});

test.each([
  { type: "set", old: entry("green"), name: "blue", renamed: entry("lime") },
  { type: "zset", old: entry("green", { score: "3" }), name: "blue", renamed: entry("lime", { score: "3" }) },
] as const)("renaming a member of a $type never replaces another one", async ({ type, old, name, renamed }) => {
  const panel = await openKey(key("tags", { type }), [old]);
  const rename = async (to: string) => {
    await userEvent.clear(panel.getByLabelText("Value"));
    await userEvent.type(panel.getByLabelText("Value"), to);
    await userEvent.click(panel.getByRole("button", { name: "Save" }));
  };
  replies[`PATCH ${BASE}/0/keys/entries`] = () => fail(409, "KEY.FIELD_EXISTS");
  await userEvent.click(panel.getByRole("button", { name: "Edit green" }));
  await rename(name);
  expect((await panel.findByRole("alert")).textContent).toBe("This key already has this item, so nothing was saved.");
  await waitFor(() => expect(document.activeElement).toBe(panel.getByLabelText("Value")));
  replies[`PATCH ${BASE}/0/keys/entries`] = () => json(200, { affected: 2 });
  await rename("lime");
  await panel.findByText("Saved");
  expect(bodiesOf(`PATCH ${BASE}/0/keys/entries`).at(-1)).toEqual({
    key: text("tags"),
    original: [old],
    put: [],
    add: [renamed],
    remove: [old],
  });
});

test("changing only the value of a hash field still replaces it", async () => {
  const owner = entry("Ann", { field: text("owner") });
  const panel = await openKey(key("cart:1", { type: "hash" }), [owner]);
  await userEvent.click(panel.getByRole("button", { name: "Edit owner" }));
  expect(panel.queryByLabelText("Field")).toBeNull();
  await userEvent.type(panel.getByLabelText("Value"), "a");
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  await panel.findByText("Saved");
  expect(bodiesOf(`PATCH ${BASE}/0/keys/entries`)).toEqual([
    { key: text("cart:1"), original: [owner], put: [{ ...owner, value: text("Anna") }], remove: [] },
  ]);
});

test("a member that is already in the set is pointed out at its value", async () => {
  const panel = await openKey(key("tags", { type: "set" }), [entry("blue")]);
  replies[`PATCH ${BASE}/0/keys/entries`] = () => fail(409, "KEY.FIELD_EXISTS");
  await userEvent.click(panel.getByRole("button", { name: "Add item" }));
  await userEvent.type(panel.getByLabelText("Value"), "blue");
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  await panel.findByRole("alert");
  await waitFor(() => expect(document.activeElement).toBe(panel.getByLabelText("Value")));
});

test("a score has to be a number, and keeps the way it was typed", async () => {
  const panel = await openKey(key("top", { type: "zset" }), [entry("ann", { score: "3" })]);
  await userEvent.click(panel.getByRole("button", { name: "Edit ann" }));
  const score = panel.getByLabelText<HTMLInputElement>("Score");
  await userEvent.clear(score);
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  expect(panel.getByRole("alert").textContent).toBe("Enter the score as a number.");
  expect(document.activeElement).toBe(score);
  await userEvent.type(score, "x-1.50e3");
  expect(score.value).toBe("-1.50e3");
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  await panel.findByText("Saved");
  expect(bodiesOf(`PATCH ${BASE}/0/keys/entries`)[0]).toMatchObject({ put: [{ score: "-1.50e3" }], remove: [] });
});

test("binary and cut values are marked and cannot be edited", async () => {
  const panel = await openKey(key("blobs", { type: "hash" }), [
    entry("", { field: text("photo"), value: { text: "/9j/4A==", encoding: "base64" } }),
    entry("start", { field: text("log"), truncated: true }),
  ]);
  expect(panel.getByText(/Binary value, shown as base64/)).toBeTruthy();
  expect(panel.getByText(/Only the first part is shown/)).toBeTruthy();
  expect(panel.queryByRole("button", { name: /^Edit/ })).toBeNull();
  expect(panel.getByRole("button", { name: "Remove photo" })).toBeTruthy();
});

test("removes a list item by its position, and says when that deletes the key", async () => {
  const item = entry("job", { field: text("0") });
  const panel = await openKey(key("queue", { type: "list" }), [item]);
  await userEvent.click(panel.getByRole("button", { name: "Remove Item 0" }));
  const dialog = await screen.findByRole("alertdialog");
  expect(dialog.textContent).toContain("the key will be deleted too");
  replies[`POST ${BASE}/0/keys/get`] = () => fail(404, "KEY.NOT_FOUND");
  await userEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
  expect(await screen.findByText("This key is gone")).toBeTruthy();
  expect(bodiesOf(`PATCH ${BASE}/0/keys/entries`)).toEqual([{ key: text("queue"), put: [], remove: [item] }]);
  await waitFor(() => expect(screen.queryByRole("link", { name: "queue" })).toBeNull());
});

const PATCH = `PATCH ${BASE}/0/keys/entries`;
const valueIn = (panel: { getByLabelText: typeof screen.getByLabelText }) =>
  panel.getByLabelText<HTMLTextAreaElement>("Value");

test("a refresh never moves an edit to another item", async () => {
  const item = key("cart:1", { type: "hash" });
  const [owner, note] = [entry("Ann", { field: text("owner") }), entry("x", { field: text("note") })];
  const panel = await openKey(item, [owner, note]);
  await userEvent.click(panel.getByRole("button", { name: "Edit note" }));
  await userEvent.type(valueIn(panel), "!");
  holds(item, [entry("9", { field: text("amount") }), owner, note]);
  await click("Refresh");
  await panel.findByText("9");
  expect(valueIn(panel).value).toBe("x!");
  holds(item, [owner]);
  await click("Refresh");
  await waitFor(() => expect(panel.queryByText("9")).toBeNull());
  expect(valueIn(panel).value).toBe("x!");
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  await panel.findByText("Saved");
  expect(bodiesOf(PATCH)).toEqual([
    { key: text("cart:1"), original: [note], put: [{ ...note, value: text("x!") }], remove: [] },
  ]);
});

test("a refresh never moves a removal to another item", async () => {
  const item = key("cart:1", { type: "hash" });
  const [owner, note] = [entry("Ann", { field: text("owner") }), entry("x", { field: text("note") })];
  const panel = await openKey(item, [owner, note]);
  await userEvent.click(panel.getByRole("button", { name: "Remove note" }));
  const dialog = await screen.findByRole("alertdialog");
  holds(item, [entry("9", { field: text("amount") }), owner, note]);
  fireEvent.click(screen.getByText("Refresh"));
  await screen.findByText("9");
  expect(within(dialog).getByText("note")).toBeTruthy();
  await userEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(bodiesOf(PATCH)).toEqual([{ key: text("cart:1"), put: [], remove: [note] }]));
});

test("what was typed stays when the key is gone or cannot be read again", async () => {
  const panel = await openKey(key("motd"), [entry("hello")]);
  await userEvent.click(panel.getByRole("button", { name: "Edit hello" }));
  await userEvent.type(valueIn(panel), "!");
  for (const [status, code] of [
    [503, "CONNECTION.LOST"],
    [404, "KEY.NOT_FOUND"],
  ] as const) {
    replies[`POST ${BASE}/0/keys/get`] = () => fail(status, code);
    await click("Refresh");
    await panel.findByRole("alert");
    expect(valueIn(panel).value).toBe("hello!");
  }
  await userEvent.click(panel.getByRole("button", { name: "Cancel" }));
  await userEvent.click(await screen.findByRole("button", { name: "Discard" }));
  expect(await screen.findByText("This key is gone")).toBeTruthy();
});

test("shows what someone else saved, and replaces it only when asked", async () => {
  const item = key("queue", { type: "list" });
  const job = (value: string) => entry(value, { field: text("0") });
  const panel = await openKey(item, [job("old")]);
  const edit = async () => {
    await userEvent.click(panel.getByRole("button", { name: "Edit Item 0" }));
    await userEvent.type(valueIn(panel), "+");
    await userEvent.click(panel.getByRole("button", { name: "Save" }));
    return panel.findByRole("alert");
  };
  replies[PATCH] = () => fail(409, "ROW.CHANGED");
  holds(item, [job("theirs")]);
  const conflict = await edit();
  expect(conflict.textContent).toContain("Someone changed this value after you opened it");
  expect(conflict.textContent).toContain("theirs");
  expect(valueIn(panel).value).toBe("old+");
  expect(panel.getByRole<HTMLButtonElement>("button", { name: "Save" }).disabled).toBe(true);
  replies[PATCH] = () => json(200, { affected: 1 });
  await userEvent.click(within(conflict).getByRole("button", { name: "Keep mine" }));
  await panel.findByText("Saved");
  expect(bodiesOf(PATCH)).toEqual(
    [job("old"), job("theirs")].map((seen) => ({
      key: text("queue"),
      original: [seen],
      put: [job("old+")],
      remove: [],
    })),
  );

  replies[PATCH] = () => fail(409, "ROW.CHANGED");
  await userEvent.click(within(await edit()).getByRole("button", { name: "Use the new value" }));
  expect(panel.queryByLabelText("Value")).toBeNull();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(bodiesOf(PATCH)).toHaveLength(3);
});

test("says so when the edited item is gone, and keeps what was typed", async () => {
  const item = key("top", { type: "zset" });
  const panel = await openKey(item, [entry("ann", { score: "3" })]);
  await userEvent.click(panel.getByRole("button", { name: "Edit ann" }));
  await userEvent.type(panel.getByLabelText("Score"), "5");
  replies[PATCH] = () => fail(409, "ROW.CHANGED");
  holds(item, [entry("bob", { score: "1" })]);
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  expect((await panel.findByRole("alert")).textContent).toContain("Nothing was saved");
  expect(panel.getByLabelText<HTMLInputElement>("Score").value).toBe("35");
  expect(panel.queryByRole("button", { name: "Keep mine" })).toBeNull();
});

test("saves nothing when nothing was changed", async () => {
  const panel = await openKey(key("motd"), [entry("a\r\nb\nc")]);
  await userEvent.click(panel.getByRole("button", { name: /^Edit/ }));
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  expect(panel.queryByLabelText("Value")).toBeNull();
  expect(bodiesOf(PATCH)).toEqual([]);
});

test("an edited text keeps its kind of line breaks", async () => {
  const panel = await openKey(key("motd"), [entry("a\r\nb\r\n")]);
  await userEvent.click(panel.getByRole("button", { name: /^Edit/ }));
  await userEvent.type(valueIn(panel), "c{Enter}");
  expect(panel.queryByText(/mixes kinds of line breaks/)).toBeNull();
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  await panel.findByText("Saved");
  expect(bodiesOf(PATCH)).toMatchObject([{ put: [{ value: text("a\r\nb\r\nc\r\n") }] }]);
});

test("warns before the line breaks of a text become all the same", async () => {
  const panel = await openKey(key("motd"), [entry("a\r\nb\n")]);
  await userEvent.click(panel.getByRole("button", { name: /^Edit/ }));
  expect(panel.queryByText(/mixes kinds of line breaks/)).toBeNull();
  await userEvent.type(valueIn(panel), "c");
  expect(panel.getByText(/mixes kinds of line breaks/)).toBeTruthy();
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  await panel.findByText("Saved");
  expect(bodiesOf(PATCH)).toMatchObject([{ put: [{ value: text("a\nb\nc") }] }]);
});

test("a stream shows each message once and takes new ones", async () => {
  const panel = await openKey(
    key("events", { type: "stream" }),
    [entry("open", { field: text("kind"), id: "5-1" }), entry("ann", { field: text("user"), id: "5-1" })],
    { length: 1 },
  );
  expect(panel.getAllByText("5-1")).toHaveLength(1);
  expect(panel.getByText("1 message")).toBeTruthy();
  expect(panel.queryByRole("button", { name: /^Edit/ })).toBeNull();
  await userEvent.click(panel.getByRole("button", { name: "Add item" }));
  await userEvent.type(panel.getByLabelText("Field"), "kind");
  await userEvent.type(panel.getByLabelText("Value"), "close");
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  await panel.findByText("Saved");
  expect(bodiesOf(`PATCH ${BASE}/0/keys/entries`)[0]).toMatchObject({ add: [{ field: text("kind"), id: null }] });
});

test("sets and removes the expiry", async () => {
  const panel = await openKey(key("motd", { ttlMs: 90_000 }), [entry("x")]);
  expect(panel.getByText("1 min 30 sec")).toBeTruthy();
  await userEvent.click(panel.getByRole("button", { name: "Change expiry" }));
  const amount = panel.getByLabelText<HTMLInputElement>("Expires in");
  await userEvent.type(amount, "0");
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  expect(panel.getByRole("alert").textContent).toBe("Enter a time of 1 or more.");
  await userEvent.type(amount, "a2.");
  expect(amount.value).toBe("02");
  await pickOption(panel.getByRole("combobox", { name: "Unit of time" }), "hours");
  await userEvent.click(panel.getByRole("button", { name: "Save" }));
  await panel.findByText("Saved");
  await userEvent.click(panel.getByRole("button", { name: "Change expiry" }));
  await userEvent.click(panel.getByRole("button", { name: "Never expire" }));
  await panel.findByText("Saved");
  expect(bodiesOf(`POST ${BASE}/0/keys/expire`).map(({ ttlMs }) => ttlMs)).toEqual([7_200_000, null]);
});

test("renaming onto another key asks before replacing it", async () => {
  const panel = await openKey(key("motd"), [entry("x")]);
  await userEvent.click(panel.getByRole("button", { name: "Rename" }));
  const input = panel.getByLabelText("New name");
  await userEvent.clear(input);
  await userEvent.click(within(panel.getByRole("form")).getByRole("button", { name: "Rename" }));
  expect(panel.getByRole("alert").textContent).toBe("Enter a name for the key.");
  replies[`POST ${BASE}/0/keys/rename`] = ({ overwrite }) => (overwrite ? json(204) : fail(409, "KEY.EXISTS"));
  await userEvent.type(input, "news");
  await userEvent.click(within(panel.getByRole("form")).getByRole("button", { name: "Rename" }));
  const dialog = await screen.findByRole("alertdialog", { name: "Replace news?" });
  await userEvent.click(within(dialog).getByRole("button", { name: "Replace it" }));
  await waitFor(() => expect(new URLSearchParams(location.search).get("key")).toBe("utf8:news"));
  expect(bodiesOf(`POST ${BASE}/0/keys/rename`).map(({ to, overwrite }) => [to, overwrite])).toEqual([
    [text("news"), false],
    [text("news"), true],
  ]);
});

test("creates a key, and points at the name when it is taken", async () => {
  await open();
  await screen.findByRole("link", { name: "motd" });
  await click("New key");
  const panel = within(await screen.findByRole("complementary", { name: "New key" }));
  await userEvent.click(panel.getByRole("button", { name: "Create key" }));
  expect(panel.getByRole("alert").textContent).toBe("Enter a name for the key.");
  replies[`POST ${BASE}/0/keys/set`] = () => fail(409, "KEY.EXISTS");
  await userEvent.type(panel.getByLabelText("Key"), "cart:1");
  await pickOption(panel.getByLabelText("Type"), "hash");
  await userEvent.type(panel.getByLabelText("Field"), "owner");
  await userEvent.type(panel.getByLabelText("Value"), "Ann");
  await userEvent.type(panel.getByLabelText("Expires in (optional)"), "5");
  await userEvent.click(panel.getByRole("button", { name: "Create key" }));
  expect((await panel.findByRole("alert")).textContent).toBe("A key with this name already exists.");
  expect(document.activeElement).toBe(panel.getByLabelText("Key"));

  replies[`POST ${BASE}/0/keys/set`] = () => json(204);
  holds(key("cart:19", { type: "hash" }), [entry("Ann", { field: text("owner") })]);
  await userEvent.type(panel.getByLabelText("Key"), "9");
  await userEvent.click(panel.getByRole("button", { name: "Create key" }));
  expect(await screen.findByRole("complementary", { name: "cart:19" })).toBeTruthy();
  expect(bodiesOf(`POST ${BASE}/0/keys/set`).at(-1)).toEqual({
    key: text("cart:19"),
    type: "hash",
    entries: [entry("Ann", { field: text("owner") })],
    ttlMs: 5000,
    mode: "create",
  });
});

test("runs a command and keeps nothing of it", async () => {
  replies[`POST ${BASE}/0/command`] = () => json(200, { reply: '"PONG"', elapsedMs: 2 });
  await open("/r/r1/0/command");
  const run = await screen.findByRole<HTMLButtonElement>("button", { name: "Run" });
  expect(run.disabled).toBe(true);
  await userEvent.type(screen.getByRole("textbox", { name: "Redis command" }), "  CONFIG SET requirepass s3cret ");
  await userEvent.click(run);
  expect(await screen.findByText('"PONG"')).toBeTruthy();
  expect(bodiesOf(`POST ${BASE}/0/command`)).toEqual([{ command: "CONFIG SET requirepass s3cret" }]);
  expect(JSON.stringify({ ...localStorage, ...sessionStorage }) + location.href).not.toContain("s3cret");

  replies[`POST ${BASE}/0/command`] = () => fail(422, "QUERY.FAILED", "SUBSCRIBE cannot be used here");
  await userEvent.click(screen.getByRole("button", { name: "Run" }));
  expect((await screen.findByRole("alert")).textContent).toContain("SUBSCRIBE cannot be used here");
  replies[`POST ${BASE}/0/command`] = () => fail(400, "REQUEST.INVALID");
  await userEvent.click(screen.getByRole("button", { name: "Run" }));
  expect(await screen.findByText(/Check that every quote is closed/)).toBeTruthy();
});

test.each(["flushall async", ' "FlushDB"', "SHUTDOWN NOSAVE"])("asks before running %s", async (command) => {
  const route = `POST ${BASE}/0/command`;
  replies[route] = () => json(200, { reply: "OK", elapsedMs: 2 });
  await open("/r/r1/0/command");
  await userEvent.type(await screen.findByRole("textbox", { name: "Redis command" }), command);
  await click("Run");
  const dialog = await screen.findByRole("alertdialog");
  expect(dialog.textContent).toContain("cache.test:6379");
  expect(dialog.textContent).toContain("database 0");
  await userEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(bodiesOf(route)).toEqual([]);
  await click("Run");
  await userEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Run it" }));
  expect(await screen.findByText("OK")).toBeTruthy();
  expect(bodiesOf(route)).toEqual([{ command: command.trim() }]);
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("opening a key leaves the form for a new one", async () => {
  await open();
  await screen.findByRole("link", { name: "motd" });
  holds(key("motd"), [entry("hello")]);
  await click("New key");
  await screen.findByRole("complementary", { name: "New key" });
  await userEvent.click(screen.getByRole("link", { name: "motd" }));
  await screen.findByRole("complementary", { name: "motd" });
  await click("Close");
  await waitFor(() => expect(screen.queryByRole("complementary")).toBeNull());
});

test("asks before what was typed is lost", async () => {
  const item = key("cart:1", { type: "hash" });
  const panel = await openKey(item, [entry("Ann", { field: text("owner") }), entry("2", { field: text("amount") })]);
  await userEvent.click(panel.getByRole("button", { name: "Edit owner" }));
  await userEvent.click(panel.getByRole("button", { name: "Edit amount" }));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  await userEvent.type(panel.getByLabelText("Value"), "0");

  const leaving = [
    () => userEvent.click(panel.getByRole("button", { name: "Close" })),
    () => userEvent.click(panel.getByRole("button", { name: "Cancel" })),
    () => userEvent.click(panel.getByRole("button", { name: "Edit owner" })),
    () => userEvent.click(panel.getByRole("button", { name: "Rename" })),
    () => click("New key"),
    () => userEvent.click(screen.getByRole("link", { name: "Command" })),
    () => userEvent.click(screen.getByRole("link", { name: "All databases" })),
    () => userEvent.click(screen.getByRole("link", { name: /^Choose another connection/ })),
  ];
  for (const leave of leaving) {
    await leave();
    const question = await screen.findByRole("alertdialog", { name: "Discard your changes?" });
    await userEvent.click(within(question).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(panel.getByLabelText<HTMLTextAreaElement>("Value").value).toBe("20");
  }

  await userEvent.click(panel.getByRole("button", { name: "Close" }));
  await userEvent.click(await screen.findByRole("button", { name: "Discard" }));
  await waitFor(() => expect(screen.queryByRole("complementary")).toBeNull());
  expect(bodiesOf(`PATCH ${BASE}/0/keys/entries`)).toEqual([]);
  await userEvent.click(screen.getByRole("link", { name: "Command" }));
  expect(await screen.findByRole("textbox", { name: "Redis command" })).toBeTruthy();
});

test("a new key that is not saved yet is not lost either", async () => {
  await open();
  await screen.findByRole("link", { name: "motd" });
  await click("New key");
  const panel = within(await screen.findByRole("complementary", { name: "New key" }));
  await userEvent.type(panel.getByLabelText("Key"), "draft");
  await userEvent.click(screen.getByRole("link", { name: "motd" }));
  await userEvent.click(
    within(await screen.findByRole("alertdialog", { name: "Discard your changes?" })).getByRole("button", {
      name: "Cancel",
    }),
  );
  expect(panel.getByLabelText<HTMLInputElement>("Key").value).toBe("draft");
});

test("searching and choosing a type keep what is being typed, without asking", async () => {
  const panel = await openKey(key("motd"), [entry("hello")]);
  await userEvent.click(panel.getByRole("button", { name: "Edit hello" }));
  await userEvent.type(panel.getByLabelText("Value"), "!");
  await userEvent.type(screen.getByRole("searchbox", { name: "Search keys" }), "mo{Enter}");
  await pickOption(screen.getByRole("combobox", { name: "Type of key" }), "string");
  await waitFor(() =>
    expect(bodiesOf(`POST ${BASE}/0/keys/search`).at(-1)).toMatchObject({ match: "*mo*", type: "string" }),
  );
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(panel.getByLabelText<HTMLTextAreaElement>("Value").value).toBe("hello!");
  await userEvent.click(panel.getByRole("button", { name: "Close" }));
  expect(await screen.findByRole("alertdialog", { name: "Discard your changes?" })).toBeTruthy();
});
