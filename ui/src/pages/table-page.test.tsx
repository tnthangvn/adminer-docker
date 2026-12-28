import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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
import { optionsOf, pickOption } from "@/test-select";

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
let hasRegex: boolean;
const user = userEvent.setup();

const sent = (method: string, end: string) =>
  calls.filter((call) => call.method === method && call.path.endsWith(end)).map(({ body }) => body);
const lastSearch = () => sent("POST", "/rows/search").at(-1) as RowSearch;

vi.stubGlobal("fetch", async (url: string, { method = "GET", body }: RequestInit) => {
  const sentBody = typeof body === "string" ? JSON.parse(body) : (body ?? {});
  const call = { method, path: decodeURIComponent(url), body: sentBody as Body };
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
  hasRegex = true;
  rows = [
    ["1", "7", "open", "first", '{"a":1}', "2026-01-02", "10.50"],
    ["2", null, "paid", "", null, "2026-01-03", "3"],
    ["3", "9", "open", LONG, "[]", "2026-01-04", null],
  ];
  const T = `${BASE}/tables/orders`;
  replies = {
    "GET /api/connections/k1": () => [
      200,
      {
        id: "k1",
        system: "postgresql",
        server: "db.local:5432",
        username: "ann",
        capabilities: { sql: true, schemas: true, structure: true, alter: true, keys: false, regex: hasRegex },
      },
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

const fillOf = (panel: HTMLElement, name: string) =>
  within(panel).getByRole("combobox", { name: `How to fill ${name}` });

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
  expect(screen.getByRole("combobox", { name: "Comparison" }).textContent).toBe("is one of");
  await user.click(screen.getByRole("button", { name: "Apply" }));
  await waitFor(() => expect(lastSearch().filters).toEqual([{ column: "note", op: "in", value: '"a,b"," ""c"""' }]));
  expect(screen.getByRole("button", { name: "Change filter on note" }).textContent).toContain("is one of");
});

async function pickFilter(column: string, op: string) {
  await user.click(screen.getByRole("button", { name: "Add filter" }));
  await user.type(screen.getByRole("searchbox", { name: "Find a column" }), `${column}{Enter}`);
  await pickOption(screen.getByRole("combobox", { name: "Comparison" }), op);
}
const apply = () => screen.getByRole<HTMLButtonElement>("button", { name: "Apply" });

test("leaves out a list of values and says that NULL is left out too", async () => {
  await open();
  await pickFilter("note", "is not one of");
  expect(screen.getByText("Rows with NULL here are left out.")).toBeTruthy();
  expect(apply().disabled).toBe(true);
  await user.type(screen.getByRole("textbox", { name: "Value" }), "a{Enter}b");
  await user.click(apply());
  await waitFor(() => expect(lastSearch().filters).toEqual([{ column: "note", op: "notIn", value: '"a","b"' }]));
  expect(screen.getByRole("button", { name: "Change filter on note" }).textContent).toContain("a, b");
});

test("shows what is wrong with a regex before using it", async () => {
  await open();
  await pickFilter("note", "matches regex");
  expect(apply().disabled).toBe(true);
  const value = screen.getByRole("textbox", { name: "Value" });
  await user.type(value, "a(");
  const count = `POST ${BASE}/tables/orders/rows/count`;
  const counted = replies[count]!;
  replies[count] = () => [422, { error: { code: "QUERY.FAILED", message: "parentheses () not balanced" } }];
  await user.click(apply());
  expect((await screen.findByRole("alert")).textContent).toBe("parentheses () not balanced");
  expect(value.getAttribute("aria-invalid")).toBe("true");
  expect(lastSearch().filters).toEqual([]);

  replies[count] = counted;
  await user.type(value, ") ");
  expect(screen.queryByRole("alert")).toBeNull();
  await user.click(apply());
  await waitFor(() => expect(lastSearch().filters).toEqual([{ column: "note", op: "matches", value: "a() " }]));
});

test("offers no regex when the database has none", async () => {
  hasRegex = false;
  await open();
  await pickFilter("note", "does not contain");
  const offered = await optionsOf(screen.getByRole("combobox", { name: "Comparison" }));
  expect(offered).toContain("is one of");
  expect(offered).not.toContain("matches regex");
  expect(offered).not.toContain("does not match regex");
});

test("fills a cell with a function of the database", async () => {
  await open();
  const panel = await startEditing();
  expect(await optionsOf(fillOf(panel, "buyer_id"))).toEqual(["Value", "NULL", "Increase by", "Decrease by", "SQL"]);
  expect(await optionsOf(fillOf(panel, "due"))).toEqual(["Value", "Today", "SQL"]);

  await pickOption(fillOf(panel, "due"), "Today");
  expect((field(panel, "due") as HTMLInputElement).value).toBe("current_date");
  await pickOption(fillOf(panel, "buyer_id"), "Increase by");
  await pickOption(fillOf(panel, "note"), "SQL");
  await press("Save");
  expect(within(panel).getByText("Enter a number, for example 1234.5.")).toBeTruthy();
  expect(within(panel).getByText("Enter an expression.")).toBeTruthy();
  await user.type(field(panel, "buyer_id"), "2");
  await user.type(field(panel, "note"), " upper(note) ");
  await press("Save");
  await screen.findByText("Saved");
  expect(sent("PATCH", "/rows")[0]!.values).toEqual({
    buyer_id: { kind: "expression", sql: '"buyer_id" + 2' },
    due: { kind: "expression", sql: "current_date" },
    note: { kind: "expression", sql: " upper(note) " },
  });
});

test("shows the reason next to the only expression the database refuses", async () => {
  await open();
  const panel = await startEditing();
  await pickOption(fillOf(panel, "note"), "SQL");
  await user.type(field(panel, "note"), "nope()");
  replies[`PATCH ${BASE}/tables/orders/rows`] = () => [
    422,
    { error: { code: "QUERY.FAILED", message: "function nope() does not exist" } },
  ];
  await press("Save");
  const reason = await within(panel).findByRole("alert");
  expect(reason.textContent).toContain("function nope() does not exist");
  expect(field(panel, "note").getAttribute("aria-describedby")).toBe(reason.parentElement!.id);
});

test("closes the row when its new key is not known", async () => {
  await open();
  const panel = await startEditing();
  await pickOption(fillOf(panel, "id"), "Increase by");
  await user.type(field(panel, "id"), "10");
  await press("Save");
  await screen.findByText("Saved");
  await waitFor(() => expect(screen.queryByRole("complementary", { name: "Row 1" })).toBeNull());
});

const FILE = `${BASE}/tables/orders/rows/file`;

async function openRowWithFile(text: string | null) {
  const photo = column("photo", "binary");
  const read = replies[`POST ${BASE}/tables/orders/rows/get`]!;
  replies[`GET ${BASE}/tables/orders/columns`] = () => [
    200,
    { kind: "table", columns: [...columns, photo], rowKey: ["id"], comment: null },
  ];
  replies[`POST ${BASE}/tables/orders/rows/get`] = async (body) => {
    const [status, row] = await read(body);
    return [status, { cells: [...(row as { cells: Cell[] }).cells, cut(text, body.binaryLimit!)] }];
  };
  replies[`GET ${FILE}/version?column=photo&key={"id":"1"}`] = () => [200, { bytes: 3, version: "v1" }];
  await open();
  await user.click(screen.getByRole("button", { name: "Open row 1" }));
  return screen.findByRole("complementary", { name: "Row 1" });
}

test("replaces a file, and asks when someone else changed it", async () => {
  const panel = await openRowWithFile("\\x010203");
  await user.click(await within(panel).findByRole("button", { name: "Replace with a file…" }));
  await within(panel).findByText("3 B");
  const input = within(panel).getByLabelText<HTMLInputElement>("File for this cell");
  const large = new File(["x"], "large.bin");
  Object.defineProperty(large, "size", { value: 64 * 1024 ** 2 + 1 });
  await user.upload(input, large);
  expect(within(panel).getByRole("alert").textContent).toBe("This file is 64.0 MB. The limit is 64.0 MB.");
  expect(within(panel).queryByRole("button", { name: "Save file" })).toBeNull();

  const file = new File(["mine"], "photo.png");
  await user.upload(input, file);
  expect(within(panel).getByText("photo.png")).toBeTruthy();
  expect(blocksClosingTheTab()).toBe(true);
  const put = (version: string) => `PUT ${FILE}?column=photo&key={"id":"1"}&version=${version}`;
  replies[put("v1")] = () => [409, { error: { code: "ROW.CHANGED", message: null } }];
  replies[put("v2")] = () => [200, { affected: 1 }];
  replies[`GET ${FILE}/version?column=photo&key={"id":"1"}`] = () => [200, { bytes: 2048, version: "v2" }];
  await press("Save file");
  const conflict = await within(panel).findByRole("alert");
  expect(conflict.textContent).toContain("2 kB");
  await user.click(within(conflict).getByRole("button", { name: "Keep mine" }));
  await screen.findByText("Saved");
  const puts = calls.filter(({ method }) => method === "PUT");
  expect(puts.map(({ body }) => body)).toEqual([file, file]);
  expect(blocksClosingTheTab()).toBe(false);
});

test.each([
  ["mysql", "One file, up to 64.0 MB, or the limit of the server if that is smaller"],
  ["postgresql", "One file, up to 64.0 MB"],
])("tells how large a file %s can take", async (system, limit) => {
  const read = replies["GET /api/connections/k1"]!;
  replies["GET /api/connections/k1"] = async (body) => {
    const [status, connection] = await read(body);
    return [status, { ...(connection as object), system }];
  };
  const panel = await openRowWithFile("\\x010203");
  await user.click(await within(panel).findByRole("button", { name: "Replace with a file…" }));
  expect(await within(panel).findByText(limit)).toBeTruthy();
});

test("a large binary value is changed only with a file", async () => {
  const panel = await openRowWithFile(`\\x${"ab".repeat(3000)}`);
  await user.click(await within(panel).findByRole("button", { name: "Edit row" }));
  expect(within(panel).queryByLabelText(/^photo /)).toBeNull();
  expect(within(panel).getByText(/^Too large to edit as text: photo\./)).toBeTruthy();
});

test("counts the rows that refer to this one and links to them", async () => {
  const reference = {
    schema: "crm",
    table: "visits",
    name: "visits_order_fkey",
    columns: ["order_id"],
    referencedColumns: ["id"],
  };
  const byBuyer = { ...reference, name: "visits_buyer_fkey", columns: ["buyer"], referencedColumns: ["buyer_id"] };
  replies[`GET ${BASE}/tables/orders/structure`] = () => [200, { referencedBy: [reference, byBuyer] }];
  const count = "/api/connections/k1/databases/shop/schemas/crm/tables/visits/rows/count";
  replies[`POST ${count}`] = () => [200, { count: 12, exact: true }];
  await open();
  await user.click(screen.getByRole("button", { name: "Open row 2" }));
  const panel = await screen.findByRole("complementary", { name: "Row 2" });
  await user.click(await within(panel).findByRole("button", { name: "Rows that refer to this one" }));
  expect(await within(panel).findByText("12 rows")).toBeTruthy();
  expect(within(panel).getByText("No value")).toBeTruthy();
  expect(sent("POST", count)).toEqual([{ filters: [{ column: "order_id", op: "eq", value: "2" }] }]);
  const link = within(panel).getByRole("link", { name: "crm.visits" });
  expect(link.getAttribute("href")).toBe("/c/k1/shop/crm/visits?filter=eq%3Aorder_id%3A2");
});

test("exports the rows that match the filters", async () => {
  await open("?filter=in:state:open%0Apaid&filter=isNotNull:note");
  await user.click(screen.getByRole("button", { name: "Export" }));
  const panel = await screen.findByRole("dialog", { name: "Export these rows" });
  expect(await within(panel).findByText("3 rows will be exported")).toBeTruthy();
  const filters = within(within(panel).getByRole("list", { name: "Filters" })).getAllByRole("listitem");
  expect(filters.map(({ textContent }) => textContent?.trim())).toEqual([
    "state is one of open, paid",
    "note is not NULL",
  ]);
  await user.click(within(panel).getByRole("button", { name: "SQL" }));
  expect(within(panel).queryByRole("checkbox", { name: /Drop existing tables/ })).toBeNull();
  await user.click(within(panel).getByRole("button", { name: "CSV" }));
  replies["POST /api/connections/k1/databases/shop/export"] = () => [200, "content"];
  vi.stubGlobal("URL", Object.assign(URL, { createObjectURL: () => "blob:file", revokeObjectURL: () => {} }));
  await user.click(within(panel).getByRole("button", { name: "Export" }));
  expect(await within(panel).findByText(/^Saved orders\.csv/)).toBeTruthy();
  expect(sent("POST", "/shop/export")).toEqual([
    {
      scope: { schema: "public", tables: [{ name: "orders", structure: false, data: true }] },
      format: "csv",
      gzip: false,
      dropExisting: false,
      filters: [
        { column: "state", op: "in", value: '"open","paid"' },
        { column: "note", op: "isNotNull", value: null },
      ],
    },
  ]);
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
  await pickOption(field(panel, "state"), "paid");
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
  await pickOption(field(panel, "state"), "paid");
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

const askToDiscard = () => screen.findByRole("alertdialog", { name: "Discard your changes?" });
const press = async (name: string) => user.click(await screen.findByRole("button", { name }));
const blocksClosingTheTab = () => !window.dispatchEvent(new Event("beforeunload", { cancelable: true }));

async function startEditing() {
  await user.click(screen.getByRole("button", { name: "Open row 1" }));
  const panel = await screen.findByRole("complementary", { name: "Row 1" });
  await user.click(await within(panel).findByRole("button", { name: "Edit row" }));
  return panel;
}

test.each([
  ["another table", () => user.click(screen.getByRole("link", { name: "events" })), "/c/k1/shop/public/events"],
  ["another screen", () => user.click(screen.getAllByRole("link", { name: "Tables" })[0]!), "/c/k1/shop/public"],
  ["the structure", () => user.click(screen.getByRole("link", { name: "Structure" })), `${PAGE}/structure`],
  ["another connection", () => user.click(screen.getByRole("link", { name: /^Choose another connection/ })), "/"],
  ["Back", async () => history.back(), PAGE],
  ["another order", () => press("due"), `${PAGE}?sort=asc:due`],
])("asks before unsaved changes are lost to %s", async (_, leave, path) => {
  await open();
  const panel = await startEditing();
  await user.type(field(panel, "note"), "!");
  expect(blocksClosingTheTab()).toBe(true);

  await leave();
  await askToDiscard();
  await press("Cancel");
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(location.pathname + location.search).toBe(PAGE);
  expect((field(panel, "note") as HTMLTextAreaElement).value).toBe("first!");

  await leave();
  await askToDiscard();
  await press("Discard");
  await waitFor(() => expect(screen.queryByRole("complementary", { name: "Row 1" })).toBeNull());
  await waitFor(() => expect(decodeURIComponent(location.pathname + location.search)).toBe(path));
  expect(blocksClosingTheTab()).toBe(false);
});

test("leaves without a question when nothing is unsaved", async () => {
  await open();
  const panel = await startEditing();
  const note = field(panel, "note");
  await user.type(note, "!");
  await user.type(note, "{Backspace}");
  expect(blocksClosingTheTab()).toBe(false);
  await user.type(note, "!");
  await user.click(within(panel).getByRole("button", { name: "Save" }));
  await screen.findByText("Saved");
  expect(blocksClosingTheTab()).toBe(false);
  await user.click(screen.getByRole("link", { name: "events" }));
  await waitFor(() => expect(location.pathname).toBe("/c/k1/shop/public/events"));
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("asks before a new row or an edited cell is lost", async () => {
  await open();
  await press("New row");
  const panel = await screen.findByRole("complementary", { name: "New row" });
  await user.type(field(panel, "note"), "new");
  await user.click(screen.getByRole("link", { name: "events" }));
  await askToDiscard();
  await press("Discard");
  await waitFor(() => expect(location.pathname).toBe("/c/k1/shop/public/events"));

  cleanup();
  await open();
  await user.dblClick(cell(0, "note"));
  const editor = await screen.findByRole("dialog", { name: "note" });
  await user.type(within(editor).getByRole("textbox"), "?");
  await user.click(screen.getByRole("link", { name: "events" }));
  await askToDiscard();
  await press("Cancel");
  expect(within(editor).getByRole<HTMLTextAreaElement>("textbox").value).toBe("first?");
  await user.keyboard("{Escape}");
  await user.click(screen.getByRole("link", { name: "events" }));
  await waitFor(() => expect(location.pathname).toBe("/c/k1/shop/public/events"));
});

test("does not log out before the question is answered", async () => {
  await open();
  const panel = await startEditing();
  await user.type(field(panel, "note"), "!");
  await user.click(screen.getByRole("button", { name: "Log out" }));
  await askToDiscard();
  expect(calls.some(({ method }) => method === "DELETE")).toBe(false);
});

test("keeps the changes when the row cannot be read again", async () => {
  await open();
  const panel = await startEditing();
  await user.type(field(panel, "note"), "!");
  replies[`POST ${BASE}/tables/orders/rows/get`] = () => [502, { error: { code: "CONNECTION.LOST" } }];
  await press("Refresh");
  await waitFor(() => expect(sent("POST", "/rows/get").length).toBeGreaterThan(1));
  expect((field(panel, "note") as HTMLTextAreaElement).value).toBe("first!");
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

test("a row the server cannot send whole is not cloned", async () => {
  const read = replies[`POST ${BASE}/tables/orders/rows/get`]!;
  replies[`POST ${BASE}/tables/orders/rows/get`] = async (body) => {
    if (!body.binaryLimit) return [422, { error: { code: "QUERY.FAILED", message: "The file is too large" } }];
    const [status, row] = await read(body);
    return [status, { cells: (row as { cells: Cell[] }).cells.map((value) => value && { ...value, truncated: true }) }];
  };
  await open();
  await user.click(screen.getByRole("button", { name: "Open row 1" }));
  const row = await screen.findByRole("complementary", { name: "Row 1" });
  await waitFor(() => expect(within(row).getByRole("button", { name: "Clone" })).toHaveProperty("disabled", false));
  await user.click(within(row).getByRole("button", { name: "Clone" }));
  expect((await within(row).findByRole("alert")).textContent).toContain("The file is too large");
  expect(screen.queryByRole("complementary", { name: "New row" })).toBeNull();
});

test("an edited text keeps its kind of line breaks", async () => {
  rows[0]![3] = "a\r\nb";
  await open();
  const panel = await startEditing();
  const save = within(panel).getByRole<HTMLButtonElement>("button", { name: "Save" });
  await user.type(field(panel, "note"), "c{Backspace}");
  expect(save.disabled).toBe(true);
  await user.type(field(panel, "note"), "{Enter}c");
  expect(within(panel).queryByText(/mixes kinds of line breaks/)).toBeNull();
  await user.click(save);
  await screen.findByText("Saved");
  expect(sent("PATCH", "/rows")).toEqual([
    { keys: [{ id: "1" }], values: { note: { kind: "value", text: "a\r\nb\r\nc" } }, original: { note: "a\r\nb" } },
  ]);
});

test("warns before the line breaks of a cell become all the same", async () => {
  rows[0]![3] = "a\r\nb\nc";
  await open();
  await user.dblClick(cell(0, "note"));
  const input = await screen.findByRole("textbox", { name: /^note/ });
  expect(screen.queryByText(/mixes kinds of line breaks/)).toBeNull();
  await user.type(input, "!");
  expect(screen.getByText(/mixes kinds of line breaks/)).toBeTruthy();
  await press("Save");
  await screen.findByText("Saved");
  expect(sent("PATCH", "/rows")[0]!.values).toEqual({ note: { kind: "value", text: "a\nb\nc!" } });
});

test("an enum can have an empty value that is not NULL", async () => {
  const [id, , , ...others] = columns;
  const size = column("state", "enum", { enumValues: ["", "open"] });
  replies[`GET ${BASE}/tables/orders/columns`] = () => [
    200,
    { kind: "table", columns: [id, columns[1], size, ...others], rowKey: ["id"], comment: null },
  ];
  await open();
  const panel = await startEditing();
  const state = field(panel, "state");
  expect(await optionsOf(state)).toEqual(["Empty text", "open", "NULL"]);
  await pickOption(state, "Empty text");
  expect(state.textContent).toBe("Empty text");
  await press("Save");
  await screen.findByText("Saved");
  expect(sent("PATCH", "/rows")[0]!.values).toEqual({ state: { kind: "value", text: "" } });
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
  await pickOption(fillOf(panel, "note"), "NULL");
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
