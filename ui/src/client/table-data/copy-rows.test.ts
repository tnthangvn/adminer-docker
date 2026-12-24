import { expect, test } from "vitest";
import type { Column, ColumnKind } from "@/client/api/generated/model";
import { writeRows } from "@/client/table-data/copy-rows";

const column = (name: string, kind: ColumnKind, generated = false): Column => ({
  name,
  type: kind,
  kind,
  nullable: true,
  primaryKey: false,
  hasDefault: false,
  generated,
});
const cell = (text: string) => ({ text, truncated: false });

const columns = [
  column("id", "number"),
  column('the "note"', "text"),
  column("extra", "json"),
  column("on", "boolean"),
  column("sum", "number", true),
].map((column, index) => ({ column, index }));
const rows = [
  [cell("12345678901234567890"), cell('it\'s "ok",\nyes'), cell('{"a": 1.10}'), cell("true"), cell("3")],
  [cell("NaN"), cell(""), null, null, null],
];
const target = { system: "postgresql" as const, schema: "public", table: 'odd"name' };

test("CSV tells an empty string from NULL", () => {
  expect(writeRows("csv", target, columns, rows)).toBe(
    'id,"the ""note""",extra,on,sum\n12345678901234567890,"it\'s ""ok"",\nyes","{""a"": 1.10}",true,3\nNaN,"",,,',
  );
});

test("JSON keeps every digit", () => {
  const text = writeRows("json", target, columns, rows);
  expect(text).toContain('"id": 12345678901234567890');
  expect(text).toContain('"extra": {"a": 1.10}');
  expect(JSON.parse(text)[1]).toEqual({ id: "NaN", 'the "note"': "", extra: null, on: null, sum: null });
});

test("INSERT quotes names and values and leaves generated columns out", () => {
  expect(writeRows("insert", target, columns, rows)).toBe(
    `INSERT INTO "public"."odd""name" ("id", "the ""note""", "extra", "on") VALUES
  (12345678901234567890, 'it''s "ok",\nyes', '{"a": 1.10}', true),
  ('NaN', '', NULL, NULL);`,
  );
});
