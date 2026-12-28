export type SchemaColumn = { name: string; type: string; nullable: boolean; primaryKey: boolean };

export type SchemaTable = { name: string; kind: "table" | "partitionedTable"; columns: SchemaColumn[] };

export type SchemaForeignKey = {
  name: string;
  table: string;
  columns: string[];
  referencedSchema: string;
  referencedTable: string;
  referencedColumns: string[];
  onUpdate: string;
  onDelete: string;
  unique: boolean;
};

export type SchemaGraph = { tables: SchemaTable[]; foreignKeys: SchemaForeignKey[] };

export type SchemaLink = {
  id: string;
  from: string;
  to: string;
  columns: string[];
  key: SchemaForeignKey;
  unique: boolean;
  viaJoinTable: boolean;
  toSharedTable: boolean;
};

export type TableNode = SchemaTable & {
  foreignKeys: SchemaForeignKey[];
  outgoing: SchemaLink[];
  incoming: SchemaLink[];
  outside: SchemaForeignKey[];
  joins: [string, string] | null;
  shared: boolean;
};

export type SchemaModel = { tables: Map<string, TableNode>; links: SchemaLink[] };

const SHARED_TABLE_REFERRERS = 12;

export function compareNames(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

export function buildSchemaModel(graph: SchemaGraph, schema: string): SchemaModel {
  const tables = new Map<string, TableNode>(
    graph.tables
      .toSorted((a, b) => compareNames(a.name, b.name))
      .map((table) => [
        table.name,
        { ...table, foreignKeys: [], outgoing: [], incoming: [], outside: [], joins: null, shared: false },
      ]),
  );

  const inside: SchemaForeignKey[] = [];
  const referrers = new Map<string, Set<string>>();
  const ordered = graph.foreignKeys.toSorted((a, b) => compareNames(a.table, b.table) || compareNames(a.name, b.name));
  for (const key of ordered) {
    const table = tables.get(key.table);
    if (!table) continue;
    table.foreignKeys.push(key);
    if (key.referencedSchema !== schema || !tables.has(key.referencedTable)) {
      table.outside.push(key);
      continue;
    }
    inside.push(key);
    if (key.table === key.referencedTable) continue;
    const names = referrers.get(key.referencedTable) ?? new Set();
    referrers.set(key.referencedTable, names.add(key.table));
  }

  for (const table of tables.values()) {
    table.shared = (referrers.get(table.name)?.size ?? 0) >= SHARED_TABLE_REFERRERS;
  }
  const joinKeys = new Set<SchemaForeignKey>();
  for (const table of tables.values()) {
    const pair = joiningKeys(table, tables);
    if (!pair) continue;
    table.joins = [pair[0].referencedTable, pair[1].referencedTable];
    for (const key of pair) joinKeys.add(key);
  }

  const links = inside.map((key) => {
    const from = tables.get(key.table)!;
    const to = tables.get(key.referencedTable)!;
    const link: SchemaLink = {
      id: JSON.stringify([key.table, key.name]),
      from: from.name,
      to: to.name,
      columns: key.columns,
      key,
      unique: key.unique,
      viaJoinTable: joinKeys.has(key),
      toSharedTable: to.shared,
    };
    from.outgoing.push(link);
    to.incoming.push(link);
    return link;
  });

  return { tables, links };
}

type KeyPair = [SchemaForeignKey, SchemaForeignKey];

function joiningKeys(table: TableNode, tables: Map<string, TableNode>): KeyPair | null {
  const keys = table.foreignKeys.filter((key) => !table.outside.includes(key) && !key.unique);
  const linking = keys.filter((key) => !tables.get(key.referencedTable)!.shared);
  const primary = table.columns.filter((column) => column.primaryKey).map((column) => column.name);

  const covering = keys.filter((key) => key.columns.some((column) => primary.includes(column)));
  const covered = primary.every((column) => covering.some((key) => key.columns.includes(column)));
  if (primary.length > 1 && covered) {
    const pair = pickPair(covering, linking);
    if (pair) return pair;
  }

  const linkColumns = new Set(table.foreignKeys.flatMap((key) => key.columns));
  const onlyLinks = table.columns.every(
    ({ name, type, primaryKey }) => primaryKey || linkColumns.has(name) || /^(timestamp|date|time)/i.test(type),
  );
  return onlyLinks && table.outside.length === 0 ? pickPair(keys, linking) : null;
}

function pickPair(keys: SchemaForeignKey[], linking: SchemaForeignKey[]): KeyPair | null {
  const narrowed = keys.filter((key) => linking.includes(key));
  const [first, second, ...rest] = narrowed.length >= 2 ? narrowed : keys;
  return first && second && rest.length === 0 ? [first, second] : null;
}
