import type { Cell, CellInput, Column, RowKey, System } from "@/client/api/generated/model";
import { functionSql, MAX_EXPRESSION_LENGTH, type CellFunction } from "@/client/table-data/cell-functions";
import { isJson } from "@/client/table-data/format-json";

export type FieldDraft =
  | { kind: "value"; text: string }
  | { kind: "null" }
  | { kind: "default" }
  | { kind: "function"; name: CellFunction; text: string };
export type RowDraft = Record<string, FieldDraft>;
export type FieldProblem = "required" | "number" | "json" | "expression" | "expressionLength";

const NUMBER = /^(?:[-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?|nan|[-+]?infinity)$/i;
const AMOUNT = /^[-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?$/i;

export const draftOfCell = (cell: Cell | null): FieldDraft =>
  cell ? { kind: "value", text: cell.text } : { kind: "null" };

export function isSameDraft(a: FieldDraft, b: FieldDraft): boolean {
  if (a.kind === "value" && b.kind === "value") return a.text === b.text;
  if (a.kind === "function" && b.kind === "function") return a.name === b.name && a.text === b.text;
  return a.kind === b.kind;
}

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

const hasEmptyValue = ({ kind, type, enumValues }: Column) =>
  kind === "text" || enumValues?.includes("") === true || /^set\(/i.test(type);

export function checkField(column: Column, draft: FieldDraft, system: System): CellInput | FieldProblem {
  const { kind, nullable } = column;
  if (draft.kind === "function") {
    const { name, text } = draft;
    if ((name === "increase" || name === "decrease") && !AMOUNT.test(text.trim())) return "number";
    if (name === "sql" && text.trim() === "") return "expression";
    if (name === "sql" && [...text].length > MAX_EXPRESSION_LENGTH) return "expressionLength";
    return { kind: "expression", sql: functionSql(column, system, name, text) };
  }
  if (draft.kind !== "value") return draft;
  if (draft.text === "" && !hasEmptyValue(column)) return nullable && kind !== "enum" ? { kind: "null" } : "required";
  if (kind === "number" && !NUMBER.test(draft.text.trim())) return "number";
  if (kind === "json" && !isJson(draft.text)) return "json";
  return draft;
}

export function checkRow(columns: readonly Column[], drafts: RowDraft, system: System) {
  const values: Record<string, CellInput> = {};
  const problems: Record<string, FieldProblem> = {};
  for (const column of columns) {
    const draft = drafts[column.name];
    if (!draft) continue;
    const checked = checkField(column, draft, system);
    if (typeof checked === "string") problems[column.name] = checked;
    else values[column.name] = checked;
  }
  return { values, problems };
}

export function keyAfter(key: RowKey, values: Record<string, CellInput>): RowKey | undefined {
  const parts: RowKey = {};
  for (const [name, text] of Object.entries(key)) {
    const value = values[name];
    if (value?.kind === "default" || value?.kind === "expression") return undefined;
    parts[name] = value ? (value.kind === "null" ? null : value.text) : text;
  }
  return parts;
}

export const textOfDraft = (draft?: FieldDraft): string | null => (draft?.kind === "value" ? draft.text : null);

export function originalOf(base: RowDraft, names: readonly string[]): Record<string, string | null> {
  return Object.fromEntries(names.map((name) => [name, textOfDraft(base[name])]));
}
