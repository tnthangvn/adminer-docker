import type { Table } from "@/client/api/generated/model";
import { groupTables, UNLINKED_GROUP } from "@/client/schema-layout/groups";
import { buildSchemaModel, type SchemaGraph } from "@/client/schema-layout/model";
import { readStored, writeStored } from "@/client/storage";

export type ListedGroup = { key: string; name: string | null; size: number };
export type ListedGroups = { groups: ListedGroup[]; groupOf: ReadonlyMap<string, ListedGroup> };

const STORAGE_KEY = "tableGroups";

export const readGroupsShown = () => readStored("localStorage", STORAGE_KEY) !== "off";
export const writeGroupsShown = (isShown: boolean) => writeStored("localStorage", STORAGE_KEY, isShown ? "on" : "off");

export function groupTableList(tables: readonly Table[], graph: SchemaGraph, schema: string): ListedGroups {
  const unlinked: ListedGroup = { key: UNLINKED_GROUP, name: null, size: 0 };
  const linked: ListedGroup[] = [];
  const known = new Map<string, ListedGroup>();
  for (const { key, name, tables: members } of groupTables(buildSchemaModel(graph, schema))) {
    if (name === null) continue;
    const group = { key, name, size: 0 };
    linked.push(group);
    for (const member of members) known.set(member, group);
  }

  const groupOf = new Map<string, ListedGroup>();
  for (const { name } of tables) {
    const group = known.get(name) ?? unlinked;
    group.size += 1;
    groupOf.set(name, group);
  }
  return { groups: [...linked, unlinked].filter(({ size }) => size > 0), groupOf };
}
