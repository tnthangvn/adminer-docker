import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import type { TableAction } from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";

const BASE = "/api/connections/k1/databases/shop/schemas/public";
let actions: TableAction[];
let refusal: string | null;
let searches: string[];
let graphStatus: number;

const GRAPH = {
  tables: ["orders", "events", "notes"].map((name) => ({
    name,
    kind: "table",
    columns: [{ name: "id", type: "bigint", nullable: false, primaryKey: true }],
  })),
  foreignKeys: [
    {
      name: "notes_order_fkey",
      table: "notes",
      columns: ["order_id"],
      referencedSchema: "public",
      referencedTable: "orders",
      referencedColumns: ["id"],
      unique: false,
    },
  ],
};

vi.stubGlobal("fetch", async (url: string, { body }: RequestInit) => {
  const json = (value: unknown) => new Response(JSON.stringify(value));
  if (url === "/api/connections/k1") return json({ id: "k1", system: "postgresql", server: "db", username: "ann" });
  if (url === `${BASE}/tables`) {
    return json(["orders", "events", "notes"].map((name) => ({ name, kind: "table", rowEstimate: 1, totalBytes: 1 })));
  }
  if (url === `${BASE}/graph`) return new Response(JSON.stringify(GRAPH), { status: graphStatus });
  if (url === `${BASE}/tables/actions`) {
    const action: TableAction = JSON.parse(String(body));
    actions.push(action);
    return json({ results: action.tables.map((table) => ({ table, error: refusal })) });
  }
  if (url.startsWith(`${BASE}/search?`)) {
    searches.push(url.split("?")[1]!);
    return json({ matches: [{ table: "notes", column: "body", count: 100 }], skipped: ["events"] });
  }
  throw new TypeError(`No reply for ${url}`);
});

beforeEach(async () => {
  localStorage.clear();
  await changeLocale("en");
  actions = [];
  searches = [];
  refusal = null;
  graphStatus = 200;
  history.replaceState(null, "", "/c/k1/shop/public");
  render(<App />);
  await screen.findByRole("link", { name: "orders" });
});

const rowLinks = () =>
  within(screen.getByRole("table"))
    .getAllByRole("link")
    .map((link) => link.textContent);

const select = (name: string) => userEvent.click(screen.getByRole("checkbox", { name }));

test("a table name opens its rows", () => {
  expect(screen.getByRole("link", { name: "orders" }).getAttribute("href")).toBe("/c/k1/shop/public/orders");
});

test("dropping one table needs its exact name", async () => {
  await select("Select orders");
  await userEvent.click(screen.getByRole("button", { name: "Drop…" }));
  const dialog = await screen.findByRole("alertdialog", { name: "Drop orders?" });
  const drop = within(dialog).getByRole<HTMLButtonElement>("button", { name: "Drop 1 table" });
  const input = within(dialog).getByRole("textbox");
  for (const text of ["Orders", "orders "]) {
    await userEvent.clear(input);
    await userEvent.type(input, `${text}{Enter}`);
    expect(drop.disabled).toBe(true);
  }
  expect(actions).toEqual([]);
  await userEvent.clear(input);
  await userEvent.type(input, "orders");
  await userEvent.click(drop);
  expect(await screen.findByText("Dropped 1 table")).toBeTruthy();
  expect(actions).toEqual([{ action: "drop", tables: ["orders"], cascade: false }]);
});

test("emptying several tables needs their number and shows why the database refused", async () => {
  refusal = "cannot truncate a table referenced in a foreign key constraint";
  await select("Select all tables");
  await userEvent.click(screen.getByRole("button", { name: "Truncate…" }));
  const dialog = await screen.findByRole("alertdialog", { name: "Empty 3 tables?" });
  await userEvent.type(within(dialog).getByRole("textbox"), "3{Enter}");
  expect((await within(dialog).findByRole("alert")).textContent).toContain("referenced in a foreign key");
  refusal = null;
  await userEvent.click(within(dialog).getByRole("checkbox"));
  await userEvent.click(within(dialog).getByRole("button", { name: "Truncate 3 tables" }));
  expect(await screen.findByText("Emptied 3 tables")).toBeTruthy();
  expect(actions.map(({ cascade }) => cascade)).toEqual([false, true]);
});

test("analyzes without asking and lists what failed", async () => {
  await select("Select notes");
  await userEvent.click(screen.getByRole("button", { name: "Analyze" }));
  expect(await screen.findByText("Analyzed 1 table")).toBeTruthy();
  refusal = "permission denied";
  await select("Select events");
  await userEvent.click(screen.getByRole("button", { name: "Vacuum" }));
  expect((await screen.findByRole("alert")).textContent).toContain("Not done for events.");
  expect(screen.queryByText("Vacuumed 1 table")).toBeNull();
});

test("searches every table and links to the matching rows", async () => {
  const input = screen.getByRole("searchbox", { name: "Search data in every table" });
  await userEvent.type(input, " a {Enter}");
  expect(searches).toEqual([]);
  await userEvent.type(input, "b {Enter}");
  const link = await screen.findByRole("link", { name: /notes/ });
  expect(searches).toEqual(["text=a+b&limitPerTable=100"]);
  expect(link.textContent).toContain("100+");
  expect(link.getAttribute("href")).toBe("/c/k1/shop/public/notes?filter=contains%3Abody%3Aa+b");
  expect(screen.getByText(/Not searched.*events/)).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Back to all tables" }));
  await waitFor(() => expect(screen.getByRole("link", { name: "orders" })).toBeTruthy());
});

test("a group shows only its tables, and hiding the groups shows them all again", async () => {
  const groups = await screen.findByRole("complementary", { name: "Groups" });
  await userEvent.click(await within(groups).findByRole("button", { name: /No links to other tables/ }));
  expect(rowLinks()).toEqual(["events"]);
  expect(location.search).toBe("?group=");
  await userEvent.click(within(groups).getByRole("button", { name: "orders 2" }));
  expect(rowLinks()).toEqual(["notes", "orders"]);
  await userEvent.click(screen.getByRole("button", { name: "Hide groups" }));
  expect(rowLinks()).toHaveLength(3);
  expect(screen.queryByRole("complementary", { name: "Groups" })).toBeNull();
  expect(localStorage.getItem("tableGroups")).toBe("off");
  await userEvent.click(screen.getByRole("button", { name: "Show groups" }));
  expect(rowLinks()).toEqual(["notes", "orders"]);
});

test("selecting all in a group leaves the other tables alone", async () => {
  await userEvent.click(await screen.findByRole("button", { name: "orders 2" }));
  await select("Select all tables");
  expect(screen.getByText("2 tables selected")).toBeTruthy();
});

test("lists every table without groups when the links cannot be read", async () => {
  cleanup();
  graphStatus = 403;
  render(<App />);
  await waitFor(() => expect(rowLinks()).toHaveLength(3));
  await waitFor(() => expect(screen.queryByRole("complementary", { name: "Groups" })).toBeNull());
  expect(screen.queryByRole("button", { name: "Hide groups" })).toBeNull();
});

test.each(["Drop…", "Truncate…"])("in Vietnamese %s asks one table for its name", async (action) => {
  await changeLocale("vi");
  await userEvent.click(await screen.findByRole("checkbox", { name: "Chọn orders" }));
  await userEvent.click(screen.getByRole("button", { name: action }));
  const dialog = within(await screen.findByRole("alertdialog", { name: /orders/ }));
  expect(dialog.getByRole("textbox", { name: "Gõ tên bảng orders để xác nhận" })).toBeTruthy();
  expect(dialog.getByText(/trong orders|orders và toàn bộ dữ liệu/)).toBeTruthy();
});

test.each(["Drop…", "Truncate…"])("in Vietnamese %s asks several tables for their number", async (action) => {
  await changeLocale("vi");
  await userEvent.click(await screen.findByRole("checkbox", { name: "Chọn mọi bảng" }));
  await userEvent.click(screen.getByRole("button", { name: action }));
  const dialog = within(await screen.findByRole("alertdialog", { name: /3 bảng/ }));
  expect(dialog.getByRole("textbox", { name: "Gõ số bảng, 3, để xác nhận" })).toBeTruthy();
  expect(dialog.getByText(/3 bảng này/)).toBeTruthy();
});
