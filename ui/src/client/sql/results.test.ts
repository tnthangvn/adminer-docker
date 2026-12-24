import { expect, test } from "vitest";
import type { ColumnKind, StatementResult } from "@/client/api/generated/model";
import { marksOf, withUniqueNames, writeResult } from "@/client/sql/results";

const column = (name: string, kind: ColumnKind = "number") => ({ name, kind, type: kind });
const cell = (text: string) => ({ text, truncated: false });
const result = (sql: string, position?: number | null): StatementResult => ({
  sql,
  elapsedMs: 1,
  notices: [],
  truncated: false,
  error: position === undefined ? null : { message: `at ${position}`, position },
});

test("marks an error where it is in the editor", () => {
  const sql = "select '😀' frm;\nselect '😀' frm;";
  const statement = "select '😀' frm";
  expect(marksOf({ sql, from: 100 }, [result(statement, 12), result(statement, 12)])).toEqual([
    { from: 100 + sql.indexOf("frm"), message: "at 12" },
    { from: 100 + sql.lastIndexOf("frm"), message: "at 12" },
  ]);
});

test("marks nothing for an error without a place or a statement the app added", () => {
  expect(marksOf({ sql: "select 1", from: 0 }, [result("select 1", null), result("COMMIT", 1)])).toEqual([]);
});

test("tells columns with the same name apart", () => {
  const names = withUniqueNames(["id", "id", "id (2)", "id"].map((name) => column(name))).map(({ name }) => name);
  expect(names).toEqual(["id", "id (3)", "id (2)", "id (4)"]);
});

test("writes every column of a result, NULL included", () => {
  const rows = { columns: [column("id"), column("id"), column("note", "text")], rows: [[cell("1"), cell("2"), null]] };
  expect(writeResult("csv", rows)).toBe("id,id,note\n1,2,");
  expect(JSON.parse(writeResult("json", rows))).toEqual([{ id: 1, "id (2)": 2, note: null }]);
});
