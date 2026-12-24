import type { Cell, CellInput, Column, RowKey } from "@/client/api/generated/model";
import { isJson } from "@/client/table-data/format-json";

export type FieldDraft = { kind: "value"; text: string } | { kind: "null" } | { kind: "default" };
export type RowDraft = Record<string, FieldDraft>;
export type FieldProblem = "required" | "number" | "json";

const NUMBER = /^(?:[-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?|nan|[-+]?infinity)$/i;

export const draftOfCell = (cell: Cell | null): FieldDraft =>
  cell ? { kind: "value", text: cell.text } : { kind: "null" };

export const isSameDraft = (a: FieldDraft, b: FieldDraft) =>
  a.kind === b.kind && (a.kind !== "value" || b.kind !== "value" || a.text === b.text);

export function draftOfRow(columns: readonly Column[], cells: readonly (Cell | null)[]): RowDraft {
  return Object.fromEntries(columns.map(({ name }, index) => [name, draftOfCell(cells[index] ?? null)]));
}

function draftOfNewField({ hasDefault, nullable }: Column): FieldDraft {
  if (hasDefault) return { kind: "default" };
  return nullable ? { kind: "null" } : { kind: "value", text: "" };
}

export function draftOfNewRow(columns: readonly Column[], copied?: RowDraft, rowKey: readonly string[] = []): RowDraft {
  return Object.fromEntries(
    columns
      .filter(({ generated }) => !generated)
      .map((column) => {
        const { name, primaryKey, hasDefault } = column;
        const isNewKey = hasDefault && (primaryKey || rowKey.includes(name));
        return [name, (!isNewKey && copied?.[name]) || draftOfNewField(column)];
      }),
  );
}

export function checkField({ kind, nullable }: Column, draft: FieldDraft): CellInput | FieldProblem {
  if (draft.kind !== "value") return draft;
  if (draft.text === "" && kind !== "text") return nullable ? { kind: "null" } : "required";
  if (kind === "number" && !NUMBER.test(draft.text.trim())) return "number";
  if (kind === "json" && !isJson(draft.text)) return "json";
  return draft;
}

export function checkRow(columns: readonly Column[], drafts: RowDraft) {
  const values: Record<string, CellInput> = {};
  const problems: Record<string, FieldProblem> = {};
  for (const column of columns) {
    const draft = drafts[column.name];
    if (!draft) continue;
    const checked = checkField(column, draft);
    if (typeof checked === "string") problems[column.name] = checked;
    else values[column.name] = checked;
  }
  return { values, problems };
}

export function keyAfter(key: RowKey, values: Record<string, CellInput>): RowKey {
  return Object.fromEntries(
    Object.entries(key).map(([name, text]) => {
      const value = values[name];
      if (value?.kind === "value") return [name, value.text];
      return [name, value?.kind === "null" ? null : text];
    }),
  );
}

export function originalOf(base: RowDraft, names: readonly string[]): Record<string, string | null> {
  return Object.fromEntries(
    names.map((name) => {
      const draft = base[name];
      return [name, draft?.kind === "value" ? draft.text : null];
    }),
  );
}
