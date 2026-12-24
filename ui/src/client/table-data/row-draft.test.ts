import { expect, test } from "vitest";
import type { Column } from "@/client/api/generated/model";
import { checkField, draftOfNewRow, keyAfter, type FieldDraft } from "@/client/table-data/row-draft";

const column = (values: Partial<Column>): Column => ({
  name: "field",
  type: "text",
  kind: "text",
  nullable: false,
  primaryKey: false,
  hasDefault: false,
  generated: false,
  ...values,
});
const value = (text: string): FieldDraft => ({ kind: "value", text });

test("an empty field is an empty string only in a text column", () => {
  expect(checkField(column({ nullable: true }), value(""))).toEqual(value(""));
  expect(checkField(column({ kind: "date", nullable: true }), value(""))).toEqual({ kind: "null" });
  expect(checkField(column({ kind: "date" }), value(""))).toBe("required");
});

test.each(["0", "-12.50", ".5", "1e-7", "12345678901234567890.10", "NaN"])("keeps the number %s as typed", (text) => {
  expect(checkField(column({ kind: "number" }), value(text))).toEqual(value(text));
});

test.each(["-", "1.2.3", "1,5", "e5", "1e"])("refuses %s as a number", (text) => {
  expect(checkField(column({ kind: "number" }), value(text))).toBe("number");
});

test("checks JSON and keeps spaces and line breaks", () => {
  expect(checkField(column({ kind: "json" }), value("{a: 1}"))).toBe("json");
  expect(checkField(column({ kind: "json" }), value('{"a": 1}'))).toEqual(value('{"a": 1}'));
  expect(checkField(column({}), value("  two\nlines "))).toEqual(value("  two\nlines "));
});

test("a copied row takes a new key when the database can make one", () => {
  const columns = [
    column({ name: "id", kind: "number", primaryKey: true, hasDefault: true }),
    column({ name: "code", primaryKey: true }),
    column({ name: "state", hasDefault: true }),
    column({ name: "note", nullable: true }),
    column({ name: "total", generated: true }),
  ];
  const copied = { id: value("5"), code: value("a"), state: value("paid"), note: value("x"), total: value("9") };
  expect(draftOfNewRow(columns, copied, ["id", "code"])).toEqual({
    id: { kind: "default" },
    code: value("a"),
    state: value("paid"),
    note: value("x"),
  });
  expect(draftOfNewRow(columns)).toEqual({
    id: { kind: "default" },
    code: value(""),
    state: { kind: "default" },
    note: { kind: "null" },
  });
});

test("follows a row whose key was changed", () => {
  expect(keyAfter({ a: "1", b: "2" }, { a: { kind: "value", text: "9" } })).toEqual({ a: "9", b: "2" });
});
