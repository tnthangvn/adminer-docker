import type { Table } from "@/client/api/generated/model";

export type TableSortKey = "name" | "rowEstimate" | "dataBytes" | "indexBytes" | "totalBytes";
export type TableSort = { key: TableSortKey; descending: boolean };

export const DEFAULT_TABLE_SORT: TableSort = { key: "totalBytes", descending: true };

const names = new Intl.Collator("en", { numeric: true });

export function matchesName(name: string, filter: string): boolean {
  return name.toLowerCase().includes(filter.trim().toLowerCase());
}

export function nextTableSort(current: TableSort, key: TableSortKey): TableSort {
  return { key, descending: current.key === key ? !current.descending : key !== "name" };
}

export function sortTables<T extends Pick<Table, "name"> & Partial<Table>>(
  tables: readonly T[],
  { key, descending }: TableSort,
): T[] {
  const direction = descending ? -1 : 1;
  return tables.toSorted((a, b) => {
    const byName = names.compare(a.name, b.name);
    if (key === "name") return direction * byName;
    const left = a[key] ?? null;
    const right = b[key] ?? null;
    if (left === right) return byName;
    if (left === null) return 1;
    if (right === null) return -1;
    return direction * (left - right);
  });
}

export function summarizeTables(tables: readonly Table[]) {
  let views = 0;
  let totalBytes = 0;
  let largestBytes = 0;
  for (const { kind, totalBytes: bytes } of tables) {
    if (kind === "view" || kind === "materializedView") views += 1;
    totalBytes += bytes ?? 0;
    largestBytes = Math.max(largestBytes, bytes ?? 0);
  }
  return { tables: tables.length - views, views, totalBytes, largestBytes };
}
