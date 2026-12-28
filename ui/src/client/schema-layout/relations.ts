import { compareNames, type SchemaLink, type SchemaModel } from "@/client/schema-layout/model";

export type Relation = { id: string; table: string; kind: "1-1" | "1-n" | "n-1" | "n-n"; via: string };
export type OutsideRelation = { id: string; schema: string; table: string; via: string };
export type TableRelations = {
  references: Relation[];
  referencedBy: Relation[];
  manyToMany: Relation[];
  outside: OutsideRelation[];
};

export function describeRelations(model: SchemaModel, name: string): TableRelations {
  const table = model.tables.get(name)!;
  const byTable = (a: Relation, b: Relation) => compareNames(a.table, b.table) || compareNames(a.via, b.via);
  const joinTables = new Set(table.incoming.filter((link) => link.viaJoinTable).map((link) => link.from));

  return {
    references: table.outgoing
      .map(({ id, to, unique, columns }): Relation => ({
        id,
        table: to,
        kind: unique ? "1-1" : "n-1",
        via: columns.join(", "),
      }))
      .sort(byTable),
    referencedBy: table.incoming
      .map(({ id, from, unique, columns }): Relation => ({
        id,
        table: from,
        kind: unique ? "1-1" : "1-n",
        via: columns.join(", "),
      }))
      .sort(byTable),
    manyToMany: [...joinTables]
      .map((join): Relation => {
        const [first, second] = model.tables.get(join)!.joins!;
        return { id: join, table: first === name ? second : first, kind: "n-n", via: join };
      })
      .sort(byTable),
    outside: table.outside.map((key) => ({
      id: key.name,
      schema: key.referencedSchema,
      table: key.referencedTable,
      via: key.columns.join(", "),
    })),
  };
}

export type LinkDescription = {
  kind: "1-1" | "n-1";
  joins: [string, string] | null;
  pairs: { from: string; to: string }[];
  optional: string[];
};

export function describeLink(model: SchemaModel, link: SchemaLink): LinkDescription {
  const table = model.tables.get(link.from)!;
  const nullable = new Set(table.columns.filter((column) => column.nullable).map((column) => column.name));
  return {
    kind: link.unique ? "1-1" : "n-1",
    joins: link.viaJoinTable ? table.joins : null,
    pairs: link.columns.map((from, i) => ({ from, to: link.key.referencedColumns[i] ?? "" })),
    optional: link.columns.filter((column) => nullable.has(column)),
  };
}

export function linkLabel({ from, to, columns, key }: SchemaLink): string {
  const end = (table: string, names: string[]) =>
    names.length > 1 ? `${table}.(${names.join(", ")})` : [table, ...names].join(".");
  return `${end(from, columns)} → ${end(to, key.referencedColumns)}`;
}
