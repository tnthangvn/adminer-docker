import { compareNames, type SchemaLink, type SchemaModel } from "@/client/schema-layout/model";

export type LinkKind = "1-1" | "n-1";

export const kindOf = ({ unique }: SchemaLink): LinkKind => (unique ? "1-1" : "n-1");
const SEEN_FROM_PARENT = { "1-1": "1-1", "n-1": "1-n" } as const;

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
  const joins = new Map(
    table.incoming.flatMap((link) => {
      const join = joinOf(model, link);
      return join ? [[link.from, join] as const] : [];
    }),
  );

  return {
    references: table.outgoing
      .map((link): Relation => ({
        id: link.id,
        table: link.to,
        kind: kindOf(link),
        via: link.columns.join(", "),
      }))
      .sort(byTable),
    referencedBy: table.incoming
      .map((link): Relation => ({
        id: link.id,
        table: link.from,
        kind: SEEN_FROM_PARENT[kindOf(link)],
        via: link.columns.join(", "),
      }))
      .sort(byTable),
    manyToMany: [...joins]
      .map(([join, { other }]): Relation => ({ id: join, table: other, kind: "n-n", via: join }))
      .sort(byTable),
    outside: table.outside.map((key) => ({
      id: key.name,
      schema: key.referencedSchema,
      table: key.referencedTable,
      via: key.columns.join(", "),
    })),
  };
}

export type Join = { first: string; second: string; other: string };

export function joinOf(model: SchemaModel, link: SchemaLink): Join | null {
  const joins = link.viaJoinTable ? model.tables.get(link.from)!.joins : null;
  if (!joins) return null;
  const [first, second] = joins;
  return { first, second, other: link.to === first ? second : first };
}

export type LinkDescription = {
  kind: LinkKind;
  join: Join | null;
  pairs: { from: string; to: string }[];
  optional: string[];
};

export function describeLink(model: SchemaModel, link: SchemaLink): LinkDescription {
  const table = model.tables.get(link.from)!;
  const nullable = new Set(table.columns.filter((column) => column.nullable).map((column) => column.name));
  return {
    kind: kindOf(link),
    join: joinOf(model, link),
    pairs: link.columns.map((from, i) => ({ from, to: link.key.referencedColumns[i] ?? "" })),
    optional: link.columns.filter((column) => nullable.has(column)),
  };
}

export function linkLabel({ from, to, columns, key }: SchemaLink): string {
  const end = (table: string, names: string[]) =>
    names.length > 1 ? `${table}.(${names.join(", ")})` : [table, ...names].join(".");
  return `${end(from, columns)} → ${end(to, key.referencedColumns)}`;
}
