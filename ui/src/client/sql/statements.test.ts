import { describe, expect, it } from "vitest";
import mysqlCases from "../../../../crates/drivers/src/mysql/split-cases.json";
import sqliteCases from "../../../../crates/drivers/src/sqlite/split-cases.json";
import { databaseOffset, splitStatements, statementAt, takePart } from "@/client/sql/statements";

const pieces = (sql: string) => splitStatements(sql, "postgresql").map(({ from, to }) => sql.slice(from, to));

describe("splitStatements", () => {
  it.each([
    ["plain statements", "select 1; select 2;\n\nselect 3", ["select 1;", "select 2;", "select 3"]],
    ["only spaces and comments", "  -- nothing; here\n /* or; here */ ", []],
    ["stray semicolons", ";; select 1;;", ["select 1;"]],
    ["strings and quoted names", `select 'a;''b;', "c;""d" ; select 2`, [`select 'a;''b;', "c;""d" ;`, "select 2"]],
    ["a backslash in a plain string", String.raw`select 'a\'; select 2`, [String.raw`select 'a\';`, "select 2"]],
    [
      "escape strings",
      String.raw`select E'it\'s; ok', e'b;' ; select 2`,
      [String.raw`select E'it\'s; ok', e'b;' ;`, "select 2"],
    ],
    ["a name that ends in e", "select type'a;b' ; select 2", ["select type'a;b' ;", "select 2"]],
    ["nested comments", "select 1 /* a; /* b; */ c; */ ; select 2", ["select 1 /* a; /* b; */ c; */ ;", "select 2"]],
    [
      "dollar quotes",
      "do $x$ begin a; $$b;$$; end $x$; select $1; select 2",
      ["do $x$ begin a; $$b;$$; end $x$;", "select $1;", "select 2"],
    ],
    ["a dollar inside a name", "select a$b$c; select $b$;$b$", ["select a$b$c;", "select $b$;$b$"]],
    [
      "rules with several actions",
      "create rule r as on insert to a do (delete from b; delete from c); select 2",
      ["create rule r as on insert to a do (delete from b; delete from c);", "select 2"],
    ],
    [
      "a function body without quotes",
      "create function f() returns int begin atomic select case when true then 1 end; select 2; end; begin; select 3",
      [
        "create function f() returns int begin atomic select case when true then 1 end; select 2; end;",
        "begin;",
        "select 3",
      ],
    ],
    ["data after copy", "copy box from stdin;\n1;2\n\\.\nselect 2", ["copy box from stdin;\n1;2\n\\.", "select 2"]],
    ["an unfinished string", "select 1; select 'a; b", ["select 1;", "select 'a; b"]],
  ])("handles %s", (_, sql, expected) => {
    expect(pieces(sql)).toEqual(expected);
  });

  it("reads a megabyte of statements quickly", () => {
    const sql = "insert into box values (1, 'a;b', $$c;d$$);\n".repeat(24_000);
    const start = performance.now();
    expect(splitStatements(sql, "postgresql")).toHaveLength(24_000);
    expect(performance.now() - start).toBeLessThan(500);
  });
});

describe("statementAt", () => {
  const sql = "select 1;  \n\nselect 2; select 3;\n\n";
  const at = (position: number) => {
    const found = statementAt(sql, splitStatements(sql, "postgresql"), position);
    return found && sql.slice(found.from, found.to);
  };

  it.each([
    ["inside a statement", 3, "select 1;"],
    ["right after its semicolon", 9, "select 1;"],
    ["later on the same line", 11, "select 1;"],
    ["on the empty line before the next one", 12, "select 2;"],
    ["after the last one", 35, "select 3;"],
  ])("finds the statement %s", (_, position, expected) => {
    expect(at(position)).toBe(expected);
  });

  it("finds nothing in an empty editor", () => {
    expect(statementAt("", [], 0)).toBeNull();
  });
});

it("turns a database position into a place in the text", () => {
  const sql = "select '😀' frm";
  expect(sql.slice(databaseOffset(sql, 12))).toBe("frm");
  expect(databaseOffset(sql, 1)).toBe(0);
  expect(databaseOffset(sql, 999)).toBe(sql.length);
});

describe.each([
  ["mysql", mysqlCases],
  ["sqlite", sqliteCases],
] as const)("splitStatements for %s, with the cases the server uses", (system, cases) => {
  it.each(cases)("handles $name", ({ sql, statements }) => {
    const found = splitStatements(sql, system).map(({ from, to }) => sql.slice(from, to));
    expect(found).toHaveLength(statements.length);
    found.forEach((piece, index) => {
      const statement = statements[index]!;
      expect(piece.startsWith(statement)).toBe(true);
      expect(piece.slice(statement.length)).toMatch(/^\s*(?:;|;;|\$\$|\/\/)?$/);
    });
  });

  it("reads a megabyte of statements quickly", () => {
    const sql = "insert into box values (1, 'a;b', \"c;d\");\n".repeat(24_000);
    const start = performance.now();
    expect(splitStatements(sql, system)).toHaveLength(24_000);
    expect(performance.now() - start).toBeLessThan(500);
  });

  it("reads a very long string", () => {
    const sql = `select '${"''\\\\x".repeat(300_000)}'; select 2`;
    expect(splitStatements(sql, system)).toHaveLength(2);
  });
});

describe("takePart", () => {
  const sql = "select 1;\ndelimiter //\ncreate trigger t begin a; b; end//\ndelimiter ;\nselect 2;";

  it("keeps the delimiter of a MySQL statement, and its place in the text", () => {
    const [first, trigger, last] = splitStatements(sql, "mysql").map((statement) => takePart(sql, statement, "mysql"));
    expect(first).toEqual({ sql: "select 1;", from: 0 });
    expect(trigger?.sql).toBe("DELIMITER //\ncreate trigger t begin a; b; end//");
    expect(splitStatements(trigger!.sql, "mysql")).toHaveLength(1);
    expect(trigger!.from + trigger!.sql.indexOf("create")).toBe(sql.indexOf("create"));
    expect(last?.sql).toBe("select 2;");
  });

  it("changes nothing for other systems", () => {
    expect(takePart(sql, { from: 10, to: 22 }, "postgresql")).toEqual({ sql: "delimiter //", from: 10 });
  });
});
