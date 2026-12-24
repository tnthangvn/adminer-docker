import type { Cell, Column } from "@/client/api/generated/model";
import { isJson } from "@/client/table-data/format-json";

export type CopyFormat = "csv" | "json" | "insert";
export type CopiedColumn = { column: Column; index: number };
type Rows = readonly (readonly (Cell | null)[])[];

const PLAIN_NUMBER = /^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:e[-+]?\d+)?$/i;

const quoteCsv = (text: string) =>
  text === "" || /[",\r\n]|^\s|\s$/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
const quoteName = (name: string) => `"${name.replaceAll('"', '""')}"`;
const quoteText = (text: string) => `'${text.replaceAll("'", "''")}'`;

const isBareValue = ({ kind }: Column, text: string) =>
  (kind === "number" && PLAIN_NUMBER.test(text)) || (kind === "boolean" && /^(?:true|false)$/.test(text));

function toCsv(columns: readonly CopiedColumn[], rows: Rows): string {
  const lines = rows.map((row) => columns.map(({ index }) => (row[index] ? quoteCsv(row[index].text) : "")).join(","));
  return [columns.map(({ column }) => quoteCsv(column.name)).join(","), ...lines].join("\n");
}

function toJson(columns: readonly CopiedColumn[], rows: Rows): string {
  const objects = rows.map((row) => {
    const fields = columns.map(({ column, index }) => {
      const text = row[index]?.text;
      const isRaw = text !== undefined && (isBareValue(column, text) || (column.kind === "json" && isJson(text)));
      return `    ${JSON.stringify(column.name)}: ${isRaw ? text : JSON.stringify(text ?? null)}`;
    });
    return `  {\n${fields.join(",\n")}\n  }`;
  });
  return `[\n${objects.join(",\n")}\n]`;
}

function toInsert(schema: string, table: string, columns: readonly CopiedColumn[], rows: Rows): string {
  const written = columns.filter(({ column }) => !column.generated);
  const values = rows.map((row) => {
    const items = written.map(({ column, index }) => {
      const cell = row[index];
      if (!cell) return "NULL";
      return isBareValue(column, cell.text) ? cell.text : quoteText(cell.text);
    });
    return `  (${items.join(", ")})`;
  });
  const names = written.map(({ column }) => quoteName(column.name)).join(", ");
  return `INSERT INTO ${quoteName(schema)}.${quoteName(table)} (${names}) VALUES\n${values.join(",\n")};`;
}

export function writeRows(
  format: CopyFormat,
  { schema, table }: { schema: string; table: string },
  columns: readonly CopiedColumn[],
  rows: Rows,
): string {
  if (format === "csv") return toCsv(columns, rows);
  return format === "json" ? toJson(columns, rows) : toInsert(schema, table, columns, rows);
}
