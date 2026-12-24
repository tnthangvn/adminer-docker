import { expect, test } from "vitest";
import {
  nextSorts,
  readTableView,
  requestFilters,
  writeTableView,
  type TableView,
} from "@/client/table-data/table-view";

const read = (search: string) => readTableView(new URLSearchParams(search));

test("a view survives the address bar", () => {
  const view: TableView = {
    filters: [
      { column: "odd:name.x%", op: "eq", value: "a:b&c=1 %" },
      { column: null, op: "contains", value: "  " },
      { column: "note", op: "in", value: "one\ntwo, three" },
      { column: "gone", op: "isNull", value: null },
    ],
    sorts: [
      { column: "desc:x", descending: true },
      { column: "id", descending: false },
    ],
    page: 3,
    limit: 500,
  };
  expect(read(writeTableView(view))).toEqual(view);
});

test("an untouched view adds nothing to the address", () => {
  expect(writeTableView(read(""))).toBe("");
});

test("ignores what it cannot read", () => {
  expect(read("?filter=nope:id:1&filter=eq:id&filter=eq:%25E0:1&filter=eq:id:&sort=id&page=-2&limit=7")).toEqual({
    filters: [],
    sorts: [],
    page: 1,
    limit: 100,
  });
});

test("sends one list item for each line", () => {
  expect(requestFilters([{ column: "note", op: "in", value: 'a\r\n\n b, "c"\n' }])).toEqual([
    { column: "note", op: "in", value: '"a"," b, ""c"""' },
  ]);
  expect(requestFilters([{ column: "note", op: "notIn", value: "a\nb" }])).toEqual([
    { column: "note", op: "notIn", value: '"a","b"' },
  ]);
  expect(requestFilters([{ column: "note", op: "matches", value: " a,b " }])[0]!.value).toBe(" a,b ");
});

test("a header goes from ascending to descending to unsorted", () => {
  const first = nextSorts([{ column: "other", descending: true }], "id");
  expect(first).toEqual([{ column: "id", descending: false }]);
  const second = nextSorts(first, "id");
  expect(second).toEqual([{ column: "id", descending: true }]);
  expect(nextSorts(second, "id")).toEqual([]);
});
