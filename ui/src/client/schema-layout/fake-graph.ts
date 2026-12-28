import type { SchemaColumn, SchemaForeignKey, SchemaGraph, SchemaTable } from "@/client/schema-layout/model";

const NOUNS =
  "harbor vessel lantern orchard barrel compass meadow anvil quarry beacon saddle kettle willow glacier marble falcon thistle canyon ribbon pebble tundra violin mortar acorn".split(
    " ",
  );
const PARTS = "log note batch label photo price stage draft visit audit limit alias route quota token badge".split(" ");
const TYPES = ["text", "varchar(120)", "integer", "numeric(12,2)", "boolean", "date", "jsonb", "timestamptz"];

export const FAKE_SCHEMA = "workshop";

export function column(name: string, type = "bigint", options: Partial<SchemaColumn> = {}): SchemaColumn {
  return { name, type, nullable: false, primaryKey: false, ...options };
}

export function table(name: string, columns: SchemaColumn[] = []): SchemaTable {
  return { name, kind: "table", columns: [column("id", "bigint", { primaryKey: true }), ...columns] };
}

export function foreignKey(from: string, columns: string[], to: string, options: Partial<SchemaForeignKey> = {}) {
  return {
    name: `${from}_${columns.join("_")}_fkey`,
    table: from,
    columns,
    referencedSchema: FAKE_SCHEMA,
    referencedTable: to,
    referencedColumns: columns.length > 1 ? columns : ["id"],
    onUpdate: "NO ACTION",
    onDelete: "NO ACTION",
    unique: false,
    ...options,
  };
}

export function fakeGraph(count: number, seed = 7): SchemaGraph {
  let state = seed;
  const random = (limit: number) => {
    state = (state * 48271) % 2147483647;
    return state % limit;
  };
  const tables: SchemaTable[] = [];
  const foreignKeys: SchemaForeignKey[] = [];
  const link = (from: SchemaTable, to: string, options: Partial<SchemaForeignKey> = {}) => {
    const name = `${to}_id`;
    if (from.columns.some((existing) => existing.name === name)) return;
    from.columns.push(column(name, "bigint", { nullable: random(3) === 0 }));
    foreignKeys.push(foreignKey(from.name, [name], to, options));
  };
  const filler = () =>
    Array.from({ length: 2 + random(12) }, (_, i) =>
      column(`${PARTS[random(PARTS.length)]}_${i}`, TYPES[random(TYPES.length)], { nullable: random(2) === 0 }),
    );

  const alone = Math.floor(count * 0.12);
  const modules = Math.max(1, Math.ceil((count - alone) / 13));
  const heads = Array.from({ length: modules }, (_, i) => {
    const round = Math.floor(i / NOUNS.length);
    return `${NOUNS[i % NOUNS.length]}${round ? round + 1 : ""}`;
  });
  for (let i = 0; tables.length < count - alone; i += 1) {
    const at = i % modules;
    const head = heads[at]!;
    const turn = Math.floor(i / modules);
    const members = tables.filter(({ name }) => name === head || name.startsWith(`${head}_`));
    if (turn === 0) {
      const root = table(head, filler());
      tables.push(root);
      if (at > 1) link(root, heads[random(at)]!);
      if (at % 5 === 0) {
        root.columns.push(column("parent_id", "bigint", { nullable: true }));
        foreignKeys.push(foreignKey(head, ["parent_id"], head));
      }
      continue;
    }
    const suffix = `${PARTS[(turn - 1) % PARTS.length]}${turn > PARTS.length ? turn : ""}`;
    if (turn % 6 === 5 && members.length > 2) {
      const [a, b] = [members[1]!.name, members[2]!.name];
      tables.push({
        name: `${head}_${suffix}`,
        kind: "table",
        columns: [column(`${a}_id`, "bigint", { primaryKey: true }), column(`${b}_id`, "bigint", { primaryKey: true })],
      });
      foreignKeys.push(
        foreignKey(`${head}_${suffix}`, [`${a}_id`], a),
        foreignKey(`${head}_${suffix}`, [`${b}_id`], b),
      );
      continue;
    }
    const child = table(`${head}_${suffix}`, filler());
    tables.push(child);
    link(child, members[random(3) ? 0 : random(members.length)]!.name, { unique: random(8) === 0 });
    if (random(4) === 0) link(child, members[random(members.length)]!.name);
    if (random(5) === 0) link(child, tables[random(tables.length - 1)]!.name);
    if (random(2) === 0) link(child, heads[0]!);
    if (random(25) === 0) link(child, "archive_box", { referencedSchema: "archive" });
  }
  for (let i = 0; tables.length < count; i += 1) tables.push(table(`${PARTS[i % PARTS.length]}_sheet_${i}`, filler()));
  return { tables, foreignKeys };
}
