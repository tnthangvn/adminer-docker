import type { Structure } from "@/client/api/generated/model";

export type Difference = { added: string[]; removed: string[]; changed: string[] };

const isSame = (first: unknown, second: unknown) => JSON.stringify(first) === JSON.stringify(second);

const editedParts = ({ kind, comment, columns, indexes, foreignKeys, checks }: Structure) => [
  kind,
  comment,
  columns,
  indexes,
  foreignKeys,
  checks,
];

export function differenceOf(before: Structure, after: Structure): Difference | null {
  if (isSame(editedParts(before), editedParts(after))) return null;
  const old = new Map(before.columns.map((column) => [column.name, column]));
  const now = new Map(after.columns.map((column) => [column.name, column]));
  return {
    added: [...now.keys()].filter((name) => !old.has(name)),
    removed: [...old.keys()].filter((name) => !now.has(name)),
    changed: [...now].filter(([name, column]) => old.has(name) && !isSame(old.get(name), column)).map(([name]) => name),
  };
}
