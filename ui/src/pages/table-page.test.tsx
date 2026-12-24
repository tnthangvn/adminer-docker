import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import type {
  Cell,
  CellInput,
  Column,
  NewRow,
  RowDeletion,
  RowSearch,
  RowSelection,
  RowUpdate,
} from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";

const BASE = "/api/connections/k1/databases/shop/schemas/public";
const PAGE = "/c/k1/shop/public/orders";
type Body = RowSearch & RowUpdate & RowDeletion & RowSelection & NewRow;
type Call = { method: string; path: string; body: Body };
type Answer = [status: number, body: unknown];
type Reply = (body: Body) => Answer | Promise<Answer>;

const column = (name: string, kind: Column["kind"], values: Partial<Column> = {}): Column => ({
  name,
  kind,
  type: kind,
  nullable: true,
  primaryKey: false,
  hasDefault: false,
  generated: false,
  comment: null,
  enumValues: null,
  references: null,
  ...values,
});
const columns = [
  column("id", "number", { primaryKey: true, nullable: false, hasDefault: true }),
  column("buyer_id", "number", { references: { schema: "crm", table: "buyers", column: "id" } }),
  column("state", "enum", { nullable: false, enumValues: ["open", "paid"] }),
  column("note", "text"),
  column("extra", "json"),
  column("due", "date", { nullable: false }),
  column("total", "number", { generated: true }),
];
type Row = (string | null)[];
const textOf = (value?: CellInput) => (value?.kind === "value" ? value.text : null);
const LONG = "x".repeat(300);
const cut = (text: string | null, limit: number): Cell | null =>
  text === null ? null : { text: text.slice(0, limit), truncated: text.length > limit };

let rows: Row[];
let calls: Call[];
let replies: Record<string, Reply>;
const user = userEvent.setup();

const sent = (method: string, end: string) =>
  calls.filter((call) => call.method === method && call.path.endsWith(end)).map(({ body }) => body);
const lastSearch = () => sent("POST", "/rows/search").at(-1) as RowSearch;

vi.stubGlobal("fetch", async (url: string, { method = "GET", body }: RequestInit) => {
  const call = { method, path: decodeURIComponent(url), body: (body ? JSON.parse(String(body)) : {}) as Body };
  calls.push(call);
  const reply = replies[`${method} ${call.path}`];
  if (!reply) throw new TypeError(`No reply for ${method} ${call.path}`);
  const [status, answer] = await reply(call.body);
  return new Response(status === 204 ? null : JSON.stringify(answer), { status });
});

beforeEach(async () => {
  localStorage.clear();
  sessionStorage.clear();
  await changeLocale("en");
  calls = [];
  rows = [
    ["1", "7", "open", "first", '{"a":1}', "2026-01-02", "10.50"],
    ["2", null, "paid", "", null, "2026-01-03", "3"],
    ["3", "9", "open", LONG, "[]", "2026-01-04", null],
  ];
  const T = `${BASE}/tables/orders`;
  replies = {
    "GET /api/connections/k1": () => [
      200,
      { id: "k1", system: "postgresql", server: "db.local:5432", username: "ann" },
    ],
    [`GET ${BASE}/tables`]: () => [
      200,
      ["orders", "events"].map((name) => ({ name, kind: "table", rowEstimate: 3, totalBytes: 8192 })),
    ],
    [`GET ${T}/columns`]: () => [200, { kind: "table", columns, rowKey: ["id"], comment: null }],
    [`POST ${T}/rows/search`]: ({ limit, offset, textLimit }: RowSearch) => [
      200,
      {
        columns: columns.map(({ name }) => name),
        rows: rows.slice(offset, offset + limit).map((row) => row.map((text) => cut(text, textLimit))),
        keys: rows.slice(offset, offset + limit).map(([id]) => ({ id })),
        hasMore: rows.length > offset + limit,
        sql: "SELECT * FROM public.orders",
        elapsedMs: 3,
      },
    ],
    [`POST ${T}/rows/count`]: () => [200, { count: rows.length, exact: true }],
    [`POST ${T}/rows/get`]: ({ key }) => {
      const row = rows.find(([id]) => id === key.id);
      return row ? [200, { cells: row.map((text) => cut(text, 1e9)) }] : [404, { error: { code: "ROW.NOT_FOUND" } }];
    },
    [`PATCH ${T}/rows`]: ({ keys, values, original }: RowUpdate) => {
      const targets = rows.filter(([id]) => keys.some((key) => key.id === id));
      const at = (name: string) => columns.findIndex((candidate) => candidate.name === name);
      const isStale = Object.entries(original ?? {}).some(([name, text]) => targets[0]?.[at(name)] !== text);
      if (isStale) return [409, { error: { code: "ROW.CHANGED", message: null } }];
      for (const [name, value] of Object.entries(values)) {
        for (const row of targets) row[at(name)] = textOf(value);
      }
      return [200, { affected: targets.length }];
    },
    [`POST ${T}/rows`]: ({ values }) => {
      rows.push(columns.map(({ name }) => (name === "id" ? "4" : textOf(values[name]))));
      return [201, { key: { id: "4" } }];
    },
    [`POST ${T}/rows/delete`]: ({ keys }) => {
      rows = rows.filter(([id]) => !keys.some((key) => key.id === id));
      return [200, { affected: keys.length }];
    },
  };
});

async function open(search = "") {
  history.replaceState(null, "", PAGE + search);
  render(<App />);
  await screen.findByRole("table", { name: "orders" });
}
const grid = () => screen.getByRole("table", { name: "orders" });
const cell = (row: number, name: string) =>
  grid().querySelector<HTMLElement>(`[data-row="${row}"] [data-column="${name}"]`)!;
const field = (panel: HTMLElement, name: string) => within(panel).getByLabelText(new RegExp(`^${name} `));

test("shows NULL, empty text, numbers and links to other rows", async () => {
  await open();
  expect(cell(1, "buyer_id").textContent).toBe("NULL");
  expect(cell(1, "note").textContent).toBe("");
  expect(cell(2, "note").textContent).toBe(`${"x".repeat(200)}…`);
  await user.click(within(cell(0, "buyer_id")).getByRole("link", { name: "7" }));
  expect(location.pathname + location.search).toBe("/c/k1/shop/crm/buyers?filter=eq%3Aid%3A7");
});

test("reads filters, sorts and the page from the address and keeps them there", async () => {
  await open("?filter=eq:state:open&sort=desc:id&limit=25");
  expect(lastSearch()).toMatchObject({
    filters: [{ column: "state", op: "eq", value: "open" }],
    sorts: [{ column: "id", descending: true }],
    limit: 25,
    offset: 0,
  });
  await user.click(within(grid()).getByRole("button", { name: "due" }));
  await waitFor(() => expect(location.search).toContain("sort=asc%3Adue"));
  expect(lastSearch().sorts).toEqual([{ column: "due", descending: false }]);
  history.back();
  await waitFor(() => expect(location.search).toBe("?filter=eq:state:open&sort=desc:id&limit=25"));
  await user.click(screen.getByRole("button", { name: "Remove filter on state" }));
  await waitFor(() => expect(lastSearch().filters).toEqual([]));
});

test("adds a filter, and a pasted list becomes one of several values", async () => {
  await open();
  await user.click(screen.getByRole("button", { name: "Add filter" }));
  await user.type(screen.getByRole("searchbox", { name: "Find a column" }), "not{Enter}");
  const value = screen.getByRole("textbox", { name: "Value" });
  await user.click(value);
  await user.paste('a,b\n "c"\n');
  expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "Comparison" }).value).toBe("in");
  await user.click(screen.getByRole("button", { name: "Apply" }));
  await waitFor(() => expect(lastSearch().filters).toEqual([{ column: "note", op: "in", value: '"a,b"," ""c"""' }]));
  expect(screen.getByRole("button", { name: "Change filter on note" }).textContent).toContain("is one of");
});

test("searches every column without trimming", async () => {
  await open();
  await user.type(screen.getByRole("searchbox", { name: "Search every column" }), " x {Enter}");
  await waitFor(() => expect(lastSearch().filters).toEqual([{ column: null, op: "contains", value: " x " }]));
});

test("remembers hidden, pinned and resized columns for this table", async () => {
  await open();
  await user.click(screen.getByRole("button", { name: "7 of 7 columns" }));
  await user.click(screen.getByRole("checkbox", { name: "extra" }));
  await user.click(screen.getByRole("button", { name: "Pin due" }));
  expect(JSON.parse(localStorage.getItem("columns:db.local:5432/shop/public/orders")!)).toMatchObject({
    hidden: ["extra"],
    pinned: ["due"],
  });
  const headers = () =>
    within(grid())
      .getAllByRole("columnheader", { hidden: true })
      .map((th) => th.textContent);
  expect(headers()).toEqual(["", "due", "id", "buyer_id", "state", "note", "total"]);
  await user.keyboard("{Escape}");
  const handle = screen.getByRole("separator", { name: "Width of note" });
  const before = Number(handle.getAttribute("aria-valuenow"));
  fireEvent.keyDown(handle, { key: "ArrowLeft" });
  expect(Number(handle.getAttribute("aria-valuenow"))).toBe(before - 16);
});

test("double click edits a cell in place and sends what was read", async () => {
  await open();
  await user.dblClick(cell(0, "note"));
  const input = await screen.findByRole("textbox", { name: /^note/ });
  await user.clear(input);
  await user.type(input, " two{Shift>}{Enter}{/Shift}lines {Enter}");
  await waitFor(() => expect(cell(0, "note").textContent).toBe(" two\nlines "));
  expect(sent("PATCH", "/rows")).toEqual([
    { keys: [{ id: "1" }], values: { note: { kind: "value", text: " two\nlines " } }, original: { note: "first" } },
  ]);
});

test("loads the whole text before editing a cell that was cut", async () => {
  await open();
  await user.dblClick(cell(2, "note"));
  const input = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: /^note/ });
  expect(input.value).toBe(LONG);
});

test("a generated column opens the row instead of an editor", async () => {
  await open();
  await user.dblClick(cell(0, "total"));
  expect(await screen.findByRole("complementary", { name: "Row 1" })).toBeTruthy();
  expect(sent("PATCH", "/rows")).toEqual([]);
});

test("shows JSON formatted", async () => {
  await open();
  await user.click(cell(0, "extra"));
  const dialog = await screen.findByRole("dialog", { name: "extra" });
  expect(dialog.querySelector("pre")!.textContent).toBe('{\n  "a": 1\n}');
  await user.click(within(dialog).getByRole("button", { name: "Copy" }));
  expect(await navigator.clipboard.readText()).toBe('{"a":1}');
});

test("edits a whole row and checks each value first", async () => {
  await open();
  await user.click(screen.getByRole("button", { name: "Open row 1" }));
  const panel = await screen.findByRole("complementary", { name: "Row 1" });
  await user.click(await within(panel).findByRole("button", { name: "Edit row" }));
  expect(within(panel).queryByLabelText(/^total /)).toBeNull();
  const save = within(panel).getByRole<HTMLButtonElement>("button", { name: "Save" });
  expect(save.disabled).toBe(true);

  const buyer = field(panel, "buyer_id") as HTMLInputElement;
  expect(buyer.inputMode).toBe("decimal");
  await user.clear(buyer);
  await user.type(buyer, "1a2b");
  expect(buyer.value).toBe("12");
  await user.clear(field(panel, "due"));
  fireEvent.change(field(panel, "extra"), { target: { value: "{a" } });
  await user.selectOptions(field(panel, "state"), "paid");
  await user.click(save);
  expect(within(panel).getByText("Enter a value. This column cannot be NULL.")).toBeTruthy();
  expect(within(panel).getByText("This is not valid JSON.")).toBeTruthy();
  expect(document.activeElement).toBe(field(panel, "extra"));
  expect(sent("PATCH", "/rows")).toEqual([]);

  await user.type(field(panel, "due"), "2027-05-06");
  fireEvent.change(field(panel, "extra"), { target: { value: "" } });
  await user.click(save);
  expect(await screen.findByText("Saved")).toBeTruthy();
  expect(sent("PATCH", "/rows")).toEqual([
    {
      keys: [{ id: "1" }],
      values: {
        buyer_id: { kind: "value", text: "12" },
        state: { kind: "value", text: "paid" },
        extra: { kind: "null" },
        due: { kind: "value", text: "2027-05-06" },
      },
      original: { buyer_id: "7", state: "open", extra: '{"a":1}', due: "2026-01-02" },
    },
  ]);
});

test("a row changed by someone else shows both values and lets me choose", async () => {
  await open();
  await user.click(screen.getByRole("button", { name: "Open row 1" }));
  const panel = await screen.findByRole("complementary", { name: "Row 1" });
  await user.click(await within(panel).findByRole("button", { name: "Edit row" }));
  const note = field(panel, "note");
  await user.clear(note);
  await user.type(note, "mine");
  await user.selectOptions(field(panel, "state"), "paid");
  rows[0]![3] = "theirs";
  const save = within(panel).getByRole<HTMLButtonElement>("button", { name: "Save" });
  await user.click(save);

  const conflict = await within(panel).findByRole("alert");
  expect(conflict.textContent).toContain("theirs");
  expect((note as HTMLTextAreaElement).value).toBe("mine");
  expect(save.disabled).toBe(true);
  expect(document.activeElement).toBe(conflict);
  await user.click(within(conflict).getByRole("button", { name: "Keep mine" }));
  await user.click(save);
  expect(await screen.findByText("Saved")).toBeTruthy();
  expect(sent("PATCH", "/rows").at(-1)!.original).toEqual({ note: "theirs", state: "open" });
  expect(rows[0]!.slice(2, 4)).toEqual(["paid", "mine"]);
});

test("asks before dropping unsaved changes, and Back closes the row", async () => {
  await open();
  await user.click(screen.getByRole("button", { name: "Open row 1" }));
  const panel = await screen.findByRole("complementary", { name: "Row 1" });
  await user.click(await within(panel).findByRole("button", { name: "Edit row" }));
  await user.type(field(panel, "note"), "!");
  await user.click(within(panel).getByRole("button", { name: "Next row" }));
  const question = await screen.findByRole("alertdialog", { name: "Discard your changes?" });
  await user.click(within(question).getByRole("button", { name: "Cancel" }));
  expect((field(panel, "note") as HTMLTextAreaElement).value).toBe("first!");
  await user.click(within(panel).getByRole("button", { name: "Next row" }));
  await user.click(await screen.findByRole("button", { name: "Discard" }));
  await screen.findByRole("complementary", { name: "Row 2" });
  history.back();
  await waitFor(() => expect(screen.queryByRole("complementary", { name: "Row 2" })).toBeNull());
  expect(location.pathname).toBe(PAGE);
});

test("a cloned row takes a new key and leaves default values to the database", async () => {
  await open();
  await user.click(screen.getByRole("button", { name: "Open row 1" }));
  const row = await screen.findByRole("complementary", { name: "Row 1" });
  await user.click(await within(row).findByRole("button", { name: "Clone" }));
  const panel = await screen.findByRole("complementary", { name: "New row" });
  await user.click(within(panel).getByRole("button", { name: "Insert row" }));
  expect(await screen.findByText("Row added")).toBeTruthy();
  const [added] = sent("POST", "/orders/rows");
  expect(Object.keys(added!.values)).toEqual(["buyer_id", "state", "note", "extra", "due"]);
});

test("copies the selected rows whole and deletes them after a question", async () => {
  await open();
  await user.click(screen.getByRole("checkbox", { name: "Select row 2" }));
  await user.keyboard("{Shift>}");
  await user.click(screen.getByRole("checkbox", { name: "Select row 3" }));
  await user.keyboard("{/Shift}");
  expect(screen.getByText("2 rows selected")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Copy" }));
  await user.click(await screen.findByRole("menuitem", { name: "CSV" }));
  expect(await screen.findByText("Copied 2 rows")).toBeTruthy();
  expect(await navigator.clipboard.readText()).toBe(
    `id,buyer_id,state,note,extra,due,total\n2,,paid,"",,2026-01-03,3\n3,9,open,${LONG},[],2026-01-04,`,
  );

  await user.click(screen.getByRole("button", { name: "Delete…" }));
  const question = await screen.findByRole("alertdialog", { name: "Delete 2 rows?" });
  expect(question.textContent).toContain("2 rows will be deleted from orders");
  await user.click(within(question).getByRole("button", { name: "Delete 2 rows" }));
  expect(await screen.findByText("Deleted 2 rows")).toBeTruthy();
  expect(sent("POST", "/rows/delete")).toEqual([{ keys: [{ id: "2" }, { id: "3" }] }]);
});

test("changes several rows at once, only the columns that were touched", async () => {
  await open();
  await user.click(screen.getByRole("checkbox", { name: "Select every row on this page" }));
  await user.click(screen.getByRole("button", { name: "Edit…" }));
  const panel = await screen.findByRole("complementary", { name: "Edit 3 rows" });
  await user.click(within(panel).getAllByRole("button", { name: "NULL" })[1]!);
  await user.click(within(panel).getByRole("button", { name: "Review…" }));
  const question = await screen.findByRole("alertdialog", { name: "Change 3 rows?" });
  expect(question.textContent).toContain("3 rows in orders");
  expect(question.textContent).toContain("note");
  await user.click(within(question).getByRole("button", { name: "Change 3 rows" }));
  expect(await screen.findByText("Changed 3 rows")).toBeTruthy();
  expect(sent("PATCH", "/rows")).toEqual([
    { keys: [{ id: "1" }, { id: "2" }, { id: "3" }], values: { note: { kind: "null" } } },
  ]);
});

test("a table without a key can be read and copied but not changed", async () => {
  replies[`GET ${BASE}/tables/orders/columns`] = () => [200, { kind: "view", columns, rowKey: [], comment: null }];
  const search = replies[`POST ${BASE}/tables/orders/rows/search`]!;
  replies[`POST ${BASE}/tables/orders/rows/search`] = async (body) => {
    const [status, page] = await search(body);
    return [status, { ...(page as object), keys: null }];
  };
  await open();
  expect(screen.queryByRole("button", { name: "New row" })).toBeNull();
  await user.dblClick(cell(0, "note"));
  const panel = await screen.findByRole("complementary", { name: "Row 1" });
  expect(panel.textContent).toContain("cannot be edited or deleted");
  expect(within(panel).queryByRole("button", { name: "Edit row" })).toBeNull();
  await user.click(screen.getByRole("checkbox", { name: "Select row 1" }));
  expect(screen.getByRole("button", { name: "Copy" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Delete…" })).toBeNull();
});

test("keeps the filters in reach when the database refuses one", async () => {
  replies[`POST ${BASE}/tables/orders/rows/search`] = () => [
    422,
    { error: { code: "QUERY.FAILED", message: 'invalid input syntax for type integer: "abc"' } },
  ];
  history.replaceState(null, "", `${PAGE}?filter=eq:id:abc`);
  render(<App />);
  expect((await screen.findByRole("alert")).textContent).toContain('invalid input syntax for type integer: "abc"');
  expect(screen.getByRole("button", { name: "Change filter on id" })).toBeTruthy();
});

test("a date filter is typed the way the database writes it", async () => {
  await open("?filter=ge:due:2026-01-03");
  await user.click(screen.getByRole("button", { name: "Change filter on due" }));
  const value = await screen.findByRole("textbox", { name: "Value" });
  expect((value as HTMLInputElement).value).toBe("2026-01-03");
});

test("keeps the numbers of the rows on screen while a slow page loads", async () => {
  rows = Array.from({ length: 30 }, (_, index) => [String(index + 1), null, "open", "", null, "2026-01-02", null]);
  await open("?limit=25");
  const search = `POST ${BASE}/tables/orders/rows/search`;
  const reply = replies[search]!;
  let arrive = () => {};
  replies[search] = async (body) => {
    await new Promise<void>((done) => (arrive = done));
    return reply(body);
  };
  await user.click(screen.getByRole("button", { name: "Next page" }));
  await waitFor(() => expect(grid().getAttribute("aria-busy")).toBe("true"));
  expect(screen.getByText("Rows 1–25 of 30")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Open row 1" }));
  expect(screen.queryByRole("complementary", { name: "Row 1" })).toBeNull();
  arrive();
  expect(await screen.findByText("Rows 26–30 of 30")).toBeTruthy();
  expect(cell(0, "id").textContent).toBe("26");
  expect(screen.getByRole("button", { name: "Open row 26" })).toBeTruthy();
});

test("the tabs lead to the rows and the structure of this table", async () => {
  await open();
  const tabs = within(screen.getByRole("navigation", { name: "Table views" }));
  expect(tabs.getByRole("link", { name: "Data" }).getAttribute("aria-current")).toBe("page");
  expect(tabs.getByRole("link", { name: "Structure" }).getAttribute("href")).toBe(`${PAGE}/structure`);
});
