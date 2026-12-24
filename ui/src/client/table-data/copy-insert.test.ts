import { expect, test } from "vitest";
import type { Column, ColumnKind, System } from "@/client/api/generated/model";
import { writeRows } from "@/client/table-data/copy-rows";

type Value = [type: string, kind: ColumnKind, text: string];

function insert(system: System, name: string, values: Value[]) {
  const columns = values.map(([type, kind], index) => ({
    index,
    column: { name: `c${index}`, type, kind, nullable: true, primaryKey: false, hasDefault: false, generated: false },
  })) satisfies { index: number; column: Column }[];
  const row = values.map(([, , text]) => ({ text, truncated: false }));
  return writeRows("insert", { system, schema: system === "postgresql" ? "public" : "-", table: name }, columns, [row]);
}
const literals = (system: System, values: Value[]) => insert(system, "t", values).split("VALUES\n  ")[1];

test("names the table the way each database does", () => {
  const one: Value[] = [["int", "number", "1"]];
  expect(insert("postgresql", 'a"b`c', one)).toBe('INSERT INTO "public"."a""b`c" ("c0") VALUES\n  (1);');
  expect(insert("sqlite", 'a"b`c', one)).toBe('INSERT INTO "a""b`c" ("c0") VALUES\n  (1);');
  expect(insert("mysql", 'a"b`c', one)).toBe('INSERT INTO `a"b``c` (`c0`) VALUES\n  (1);');
});

test("writes MySQL values", () => {
  expect(
    literals("mysql", [
      ["varchar(9)", "text", "it's \\ \0"],
      ["blob", "binary", "0xDEADBEEF"],
      ["blob", "binary", "0x"],
      ["bit(4)", "other", "0101"],
      ["tinyint(1)", "boolean", "true"],
      ["tinyint(1)", "boolean", "5"],
      ["point", "other", "POINT(1 2)"],
      ["geometry", "other", "SRID=4326;POINT(1 2)"],
      ["set('a','b')", "other", ""],
    ]),
  ).toBe(
    "('it''s \\\\ \\0', X'DEADBEEF', X'', b'0101', true, '5', ST_GeomFromText('POINT(1 2)'), " +
      "ST_GeomFromText('POINT(1 2)', 4326), '');",
  );
});

test("writes SQLite values", () => {
  expect(
    literals("sqlite", [
      ["TEXT", "text", "it's \\"],
      ["TEXT", "text", "x'00'"],
      ["TEXT", "text", "a\0ế"],
      ["BLOB", "binary", "x'00ff'"],
      ["BLOB", "binary", "plain"],
      ["REAL", "number", "1.0"],
      ["REAL", "number", "-inf"],
      ["", "other", "5"],
      ["", "other", "05"],
      ["", "other", "x'0a'"],
      ["STRING", "other", "5"],
    ]),
  ).toBe(
    "('it''s \\', 'x''00''', replace('a<0>ế', '<0>', char(0)), X'00ff', 'plain', 1.0, -9e999, 5, '05', X'0a', '5');",
  );
});

test("writes PostgreSQL values", () => {
  expect(
    literals("postgresql", [
      ["text", "text", "it's \\"],
      ["bytea", "binary", "\\xdeadbeef"],
      ["numeric", "number", "NaN"],
      ["bit(4)", "other", "0101"],
    ]),
  ).toBe("('it''s \\', '\\xdeadbeef', 'NaN', '0101');");
});

test("writes line breaks so that an editor cannot change them", () => {
  const text: Value[] = [["text", "text", "it's \\\r\n<13>\n"]];
  expect(literals("mysql", text)).toBe("('it''s \\\\\\r\n<13>\n');");
  expect(literals("postgresql", text)).toBe("(E'it''s \\\\\\r\n<13>\n');");
  expect(literals("sqlite", text)).toBe("(replace('it''s \\<13+>\n<13>\n', '<13+>', char(13)));");
  expect(literals("sqlite", [["text", "text", "a\0b\r"]])).toBe(
    "(replace(replace('a<0>b<13>', '<13>', char(13)), '<0>', char(0)));",
  );
});

test("quotes a number that is too long for a MySQL number", () => {
  const small = `0.${"0".repeat(299)}1`;
  expect(literals("mysql", [["double", "number", small]])).toBe(`('${small}');`);
  expect(literals("postgresql", [["double precision", "number", small]])).toBe(`(${small});`);
});
