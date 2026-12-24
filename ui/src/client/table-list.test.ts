import { expect, test } from "vitest";
import type { Table } from "@/client/api/generated/model";
import { DEFAULT_TABLE_SORT, matchesName, nextTableSort, sortTables, summarizeTables } from "@/client/table-list";

const table = (name: string, totalBytes: number | null, kind: Table["kind"] = "table"): Table => ({
  name,
  kind,
  totalBytes,
});
const tables = [table("item_10", 5), table("a_view", null, "view"), table("item_2", 5), table("big", 90)];
const namesOf = (list: Table[]) => list.map(({ name }) => name);

test("starts with the largest table and keeps unknown sizes last", () => {
  expect(namesOf(sortTables(tables, DEFAULT_TABLE_SORT))).toEqual(["big", "item_2", "item_10", "a_view"]);
});

test("keeps unknown sizes last in ascending order too", () => {
  expect(namesOf(sortTables(tables, { key: "totalBytes", descending: false }))).toEqual([
    "item_2",
    "item_10",
    "big",
    "a_view",
  ]);
});

test("sorts names with numbers in counting order", () => {
  expect(namesOf(sortTables(tables, { key: "name", descending: false }))).toEqual([
    "a_view",
    "big",
    "item_2",
    "item_10",
  ]);
});

test("a second click on a column reverses it, a new column starts at its useful end", () => {
  expect(nextTableSort(DEFAULT_TABLE_SORT, "totalBytes")).toEqual({ key: "totalBytes", descending: false });
  expect(nextTableSort(DEFAULT_TABLE_SORT, "name")).toEqual({ key: "name", descending: false });
  expect(nextTableSort(DEFAULT_TABLE_SORT, "rowEstimate")).toEqual({ key: "rowEstimate", descending: true });
});

test("filters by any part of the name, ignoring case and outer spaces", () => {
  expect(matchesName("Order_Items", " item ")).toBe(true);
  expect(matchesName("orders", "")).toBe(true);
  expect(matchesName("orders", "%")).toBe(false);
});

test("counts tables and views apart and adds up known sizes", () => {
  expect(summarizeTables([...tables, table("mat", 10, "materializedView")])).toEqual({
    tables: 3,
    views: 2,
    totalBytes: 110,
    largestBytes: 90,
  });
});
