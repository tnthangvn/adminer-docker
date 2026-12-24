import { expect, test } from "vitest";
import { appliedStatements } from "@/client/alter/applied-statements";
import { differenceOf } from "@/client/alter/difference";
import { problemsOf } from "@/client/alter/form-problems";
import { lossesOf } from "@/client/alter/losses";
import { changeForm, draftOf, formOf, newForm, type FormAction, type TableForm } from "@/client/alter/table-form";
import type { Structure, StructureColumn, System } from "@/client/api/generated/model";

const column = (name: string, type: string, values: Partial<StructureColumn> = {}): StructureColumn => ({
  name,
  type,
  kind: "text",
  nullable: false,
  primaryKey: false,
  hasDefault: false,
  generated: false,
  ...values,
});

const index = (name: string, columns: string[], definition: string, values = {}) => ({
  name,
  columns,
  definition,
  unique: false,
  primary: false,
  method: "btree",
  ...values,
});

const STRUCTURE: Structure = {
  kind: "table",
  comment: "Boats for hire",
  columns: [
    column("id", "bigint", { identity: "always", generated: true }),
    column("moored at", "text", { nullable: true }),
    column("length", "numeric(6,2)", { default: "0", hasDefault: true }),
    column("feet", "numeric", { generated: true, default: "(length * 3.28)" }),
    column("towed_by", "bigint", { nullable: true }),
  ],
  indexes: [
    index("boat_pkey", ["id"], "CREATE UNIQUE INDEX boat_pkey ON dock.boat USING btree (id)", {
      primary: true,
      unique: true,
    }),
    index(
      "boat_lower",
      ['lower("moored at")'],
      'CREATE INDEX boat_lower ON dock.boat USING btree (lower("moored at"))',
    ),
    index("boat_length", ["length"], "CREATE INDEX boat_length ON dock.boat USING btree (length)"),
  ],
  foreignKeys: [
    {
      name: "boat_towed_by_fkey",
      columns: ["towed_by"],
      referencedSchema: "dock",
      referencedTable: "boat",
      referencedColumns: ["id"],
      onUpdate: "NO ACTION",
      onDelete: "SET NULL",
    },
  ],
  referencedBy: [],
  checks: [
    { name: "boat_length_check", definition: "CHECK ((length > (0)::numeric))" },
    { name: "boat_moored_check", definition: `CHECK (("moored at" <> 'length_max'::text))` },
  ],
  triggers: [],
  partitions: [],
  createSql: "",
};

const opened = () => formOf("boat", "dock", STRUCTURE);
const after = (form: TableForm, ...actions: FormAction[]) => actions.reduce(changeForm, form);
const remove = (name: string, list: "columns" | "indexes" = "columns"): FormAction => ({
  type: "remove",
  list,
  id: `kept:${name}`,
});

test("an untouched table is sent back exactly as it was read", () => {
  const draft = draftOf(opened(), "dock");
  expect(draft.columns.map(({ originalName, name, type, nullable }) => [originalName, name, type, nullable])).toEqual(
    STRUCTURE.columns.map(({ name, type, nullable }) => [name, name, type, nullable]),
  );
  expect(draft.columns.map(({ identity }) => identity)).toEqual([true, false, false, false, false]);
  expect(draft.columns[2]!.default).toEqual({ kind: "expression", sql: "0" });
  expect(draft.indexes.map(({ originalName, columns }) => [originalName, columns])).toEqual(
    STRUCTURE.indexes.map(({ name, columns }) => [name, columns]),
  );
  expect(draft.foreignKeys).toEqual(STRUCTURE.foreignKeys.map((key) => ({ ...key, originalName: key.name })));
  expect(problemsOf(opened(), "postgresql")).toEqual({});
});

test("only a column that was removed is missing, and it can be put back", () => {
  const names = (form: TableForm) => draftOf(form, "dock").columns.map(({ originalName }) => originalName);
  const removed = after(opened(), remove("feet"));
  expect(names(removed)).toEqual(["id", "moored at", "length", "towed_by"]);
  expect(names(after(removed, { type: "restore", list: "columns", id: "kept:feet" }))).toEqual(names(opened()));
});

test("indexes and foreign keys follow renamed columns and a renamed table", () => {
  const draft = draftOf(
    after(
      opened(),
      { type: "table", values: { name: " ship " } },
      { type: "change", list: "columns", id: "kept:id", values: { name: "length" } },
      { type: "change", list: "columns", id: "kept:length", values: { name: "id" } },
    ),
    "dock",
  );
  expect(draft.name).toBe("ship");
  expect(draft.indexes.map(({ columns }) => columns)).toEqual([["length"], ['lower("moored at")'], ["id"]]);
  expect(draft.foreignKeys[0]).toMatchObject({ referencedTable: "ship", referencedColumns: ["length"] });
});

test("an index or a foreign key on a removed column is refused, not dropped in silence", () => {
  const removed = after(opened(), remove("length"), remove("towed_by"));
  expect(problemsOf(removed, "postgresql")).toEqual({
    "kept:boat_length.columns": "columnRemoved",
    "kept:boat_towed_by_fkey.columns": "columnRemoved",
  });
});

test("a new table needs a name, a named column and a type", () => {
  const form = after(newForm("dock"), { type: "add", list: "foreignKeys", schema: "dock" });
  expect(problemsOf(form, "postgresql")).toEqual({
    "table.name": "nameRequired",
    "new:1.name": "nameRequired",
    "new:1.type": "typeRequired",
    "new:2.table": "tableRequired",
    "new:2.columns": "columnsRequired",
  });
});

test("an auto increment column needs the key its database asks for", () => {
  const indexes = (values: Partial<TableForm["indexes"][number]>) => {
    const change = { type: "change", list: "indexes", id: "kept:boat_pkey", values } as const;
    return ["postgresql", "mysql", "sqlite"].map(
      (system) => problemsOf(after(opened(), change), system as System)["kept:id.identity"],
    );
  };
  expect(indexes({})).toEqual([undefined, undefined, undefined]);
  expect(indexes({ isRemoved: true })).toEqual([undefined, "identityNeedsIndex", "identityNeedsOwnKey"]);
  expect(indexes({ kind: "unique" })).toEqual([undefined, undefined, "identityNeedsOwnKey"]);
  expect(indexes({ columns: ["kept:id", "kept:feet"] })).toEqual([undefined, undefined, "identityNeedsOwnKey"]);
});

test("names PostgreSQL would cut are refused, and so are duplicates", () => {
  const long = "đ".repeat(32);
  const named = (name: string) =>
    after(opened(), { type: "change", list: "columns", id: "kept:feet", values: { name } });
  expect(problemsOf(named(long), "postgresql")).toEqual({ "kept:feet.name": "nameTooLong" });
  expect(problemsOf(named(long), "mysql")).toEqual({});
  expect(problemsOf(named("length "), "postgresql")).toEqual({ "kept:feet.name": "nameTaken" });
});

test("lists what goes with a removed column, without matching parts of other names", () => {
  const form = after(opened(), remove("length"), remove("boat_length", "indexes"), {
    type: "change",
    list: "columns",
    id: "kept:towed_by",
    values: { type: "integer" },
  });
  expect(lossesOf(STRUCTURE, form, "postgresql")).toEqual({
    columns: ["length"],
    types: [{ name: "towed_by", from: "bigint", to: "integer" }],
    indexes: ["boat_length"],
    foreignKeys: [],
    checks: ["boat_length_check"],
  });
  const quoted = lossesOf(STRUCTURE, after(opened(), remove("moored at")), "postgresql");
  expect([quoted.indexes, quoted.checks]).toEqual([["boat_lower"], ["boat_moored_check"]]);
});

test("a column name with symbols of a pattern is matched as text", () => {
  const structure = {
    ...STRUCTURE,
    columns: [column("a+b-c (d)", "text"), column("e", "text")],
    indexes: [],
    foreignKeys: [],
    checks: [
      { name: "one", definition: `CHECK (("a+b-c (d)" <> ''::text))` },
      { name: "two", definition: "CHECK ((e <> 'aab-c'::text))" },
    ],
  };
  const form = after(formOf("odd", "dock", structure), remove("a+b-c (d)"));
  expect(lossesOf(structure, form, "postgresql").checks).toEqual(["one"]);
});

test("an index is lost with a column that is only in its expression or its condition", () => {
  const structure = {
    ...STRUCTURE,
    columns: ["id", "note", "paid"].map((name) => column(name, "text")),
    indexes: [
      index("by_note", ["lower(note)"], "CREATE INDEX by_note ON t (lower(note))"),
      index("by_paid", ["id"], "CREATE INDEX by_paid ON t (id) WHERE paid"),
      index("by_quoted", ["id"], 'CREATE INDEX by_quoted ON "paid" ("id") WHERE "note" IS NOT NULL'),
    ],
    foreignKeys: [],
    checks: [],
  };
  const lost = (name: string) =>
    lossesOf(structure, after(formOf("t", "main", structure), remove(name)), "sqlite").indexes;
  expect(lost("note")).toEqual(["by_note", "by_quoted"]);
  expect(lost("paid")).toEqual(["by_paid"]);
});

test.each<[System, string, string, boolean]>([
  ["sqlite", "note", "CREATE INDEX i ON t (lower(NOTE))", true],
  ["sqlite", "Note", 'CREATE INDEX i ON t ("nOTE")', true],
  ["sqlite", "note", "CREATE INDEX i ON t ([Note])", true],
  ["sqlite", "note", "CREATE INDEX i ON t (NOTES)", false],
  ["mysql", "Note", "KEY `i` ((lower(`note`)))", true],
  ["mysql", "a`b", "KEY `i` (`a``b`)", true],
  ["postgresql", "note", "CREATE INDEX i ON t (lower(NOTE))", true],
  ["postgresql", "note", 'CREATE INDEX i ON t ("note")', true],
  ["postgresql", "note", 'CREATE INDEX i ON t ("Note")', false],
  ["postgresql", "Note", 'CREATE INDEX i ON t ("Note")', true],
  ["postgresql", "Note", "CREATE INDEX i ON t (note)", false],
  ["postgresql", 'say "hi"', 'CREATE INDEX i ON t ("say ""hi""")', true],
])("%s: column %s in %s", (system, name, definition, isLost) => {
  const structure = {
    ...STRUCTURE,
    columns: [column(name, "text"), column("other", "text")],
    indexes: [index("i", ["x"], definition)],
    foreignKeys: [],
    checks: [],
  };
  const form = after(formOf("t", "main", structure), remove(name));
  expect(lossesOf(structure, form, system).indexes).toEqual(isLost ? ["i"] : []);
});

test("names the columns someone else added, deleted and changed", () => {
  const [id, moored, length, ...rest] = STRUCTURE.columns;
  const now = {
    ...STRUCTURE,
    columns: [id!, { ...length!, nullable: true }, ...rest, column("paint", "text")],
  };
  expect(differenceOf(STRUCTURE, now)).toEqual({ added: ["paint"], removed: [moored!.name], changed: ["length"] });
  expect(differenceOf(STRUCTURE, { ...STRUCTURE, indexes: [] })).toEqual({ added: [], removed: [], changed: [] });
  expect(differenceOf(STRUCTURE, { ...STRUCTURE, createSql: "AUTO_INCREMENT=9", referencedBy: [] })).toBeNull();
});

test("reads how many statements had already run", () => {
  expect(appliedStatements("Duplicate key\n2 of 5 statements had already run and cannot be undone")).toEqual({
    applied: "2",
    total: "5",
    message: "Duplicate key",
  });
  expect(appliedStatements("Duplicate key")).toBeUndefined();
});
