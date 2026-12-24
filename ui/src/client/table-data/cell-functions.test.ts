import { expect, test } from "vitest";
import type { Column, ColumnKind, System } from "@/client/api/generated/model";
import { functionsFor, newUuid, type CellFunction } from "@/client/table-data/cell-functions";
import { checkField, isSameDraft } from "@/client/table-data/row-draft";

const column = (kind: ColumnKind, name = "field"): Column => ({
  name,
  kind,
  type: kind,
  nullable: true,
  primaryKey: false,
  hasDefault: false,
  generated: false,
});
const sql = (kind: ColumnKind, system: System, name: CellFunction, text = "", columnName?: string) =>
  checkField(column(kind, columnName), { kind: "function", name, text }, system);

test("offers only what fits the column, the database and the kind of change", () => {
  expect(functionsFor(column("number"), "postgresql", "edit")).toEqual(["increase", "decrease", "sql"]);
  expect(functionsFor(column("number"), "postgresql", "new")).toEqual(["sql"]);
  expect(functionsFor(column("date"), "mysql", "bulk")).toEqual(["today", "sql"]);
  expect(functionsFor(column("json"), "mysql", "edit")).toEqual(["sql"]);
  expect(functionsFor(column("text"), "sqlite", "new")).toEqual(["uuid", "sql"]);
  expect(functionsFor(column("text"), "sqlite", "bulk")).toEqual(["sql"]);
  expect(functionsFor(column("uuid"), "postgresql", "bulk")).toEqual(["uuid", "sql"]);
});

test("writes the function of each database", () => {
  expect(sql("timestamp", "postgresql", "now")).toEqual({ kind: "expression", sql: "now()" });
  expect(sql("time", "mysql", "now")).toEqual({ kind: "expression", sql: "CURTIME()" });
  expect(sql("date", "sqlite", "today")).toEqual({ kind: "expression", sql: "CURRENT_DATE" });
  expect(sql("text", "mysql", "uuid")).toEqual({ kind: "expression", sql: "UUID()" });
  expect(sql("uuid", "postgresql", "uuid")).toEqual({ kind: "expression", sql: "gen_random_uuid()" });
});

test("increases and decreases by a number and nothing else", () => {
  expect(sql("number", "postgresql", "increase", " 5 ", 'a"b')).toEqual({ kind: "expression", sql: '"a""b" + 5' });
  expect(sql("number", "mysql", "decrease", "-1.5", "a`b")).toEqual({ kind: "expression", sql: "`a``b` - -1.5" });
  for (const text of ["", "x", "1; DROP", "infinity", "nan", "1,5"]) {
    expect(sql("number", "postgresql", "increase", text)).toBe("number");
  }
});

test("sends an expression as written", () => {
  expect(sql("text", "postgresql", "sql", " upper('a')\n")).toEqual({ kind: "expression", sql: " upper('a')\n" });
  expect(sql("text", "postgresql", "sql", " \n")).toBe("expression");
  expect(sql("text", "postgresql", "sql", "x".repeat(10_001))).toBe("expressionLength");
  const written = { kind: "function", name: "sql", text: "1" } as const;
  expect(isSameDraft(written, { ...written })).toBe(true);
  expect(isSameDraft(written, { ...written, text: "2" })).toBe(false);
});

test("makes a random version 4 UUID", () => {
  expect(newUuid()).toMatch(/^[\da-f]{8}-[\da-f]{4}-4[\da-f]{3}-[89ab][\da-f]{3}-[\da-f]{12}$/);
  expect(newUuid()).not.toBe(newUuid());
});
