import type { Cell, Column } from "@/client/api/generated/model";
import { readStored, writeStored } from "@/client/storage";

export type ColumnLayout = { hidden: string[]; pinned: string[]; widths: Record<string, number> };

export const MIN_COLUMN_WIDTH = 60;
const MAX_FIRST_WIDTH = 320;
const CHARACTER_WIDTH = 7.3;
const CELL_PADDING = 26;
const SAMPLE_ROWS = 50;

const strings = (value: unknown) =>
  Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];

const storageKey = (table: string) => `columns:${table}`;

export function readColumnLayout(table: string): ColumnLayout {
  try {
    const { hidden, pinned, widths } = JSON.parse(readStored("localStorage", storageKey(table)) ?? "{}");
    return {
      hidden: strings(hidden),
      pinned: strings(pinned),
      widths: Object.fromEntries(
        Object.entries(widths ?? {}).filter((entry): entry is [string, number] => Number.isFinite(entry[1])),
      ),
    };
  } catch {
    return { hidden: [], pinned: [], widths: {} };
  }
}

export function writeColumnLayout(table: string, layout: ColumnLayout) {
  writeStored("localStorage", storageKey(table), JSON.stringify(layout));
}

export const toggled = (names: readonly string[], name: string) =>
  names.includes(name) ? names.filter((other) => other !== name) : [...names, name];

export function guessWidth(name: string, index: number, rows: readonly (Cell | null)[][]): number {
  let characters = name.length + 2;
  for (const row of rows.slice(0, SAMPLE_ROWS)) characters = Math.max(characters, row[index]?.text.length ?? 4);
  return Math.round(Math.min(MAX_FIRST_WIDTH, Math.max(MIN_COLUMN_WIDTH, characters * CHARACTER_WIDTH + CELL_PADDING)));
}

export function shownColumns(columns: readonly Column[], { hidden, pinned }: ColumnLayout) {
  const shown = columns
    .map((column, index) => ({ column, index, isPinned: pinned.includes(column.name) }))
    .filter(({ column }) => !hidden.includes(column.name));
  return [...shown.filter(({ isPinned }) => isPinned), ...shown.filter(({ isPinned }) => !isPinned)];
}
