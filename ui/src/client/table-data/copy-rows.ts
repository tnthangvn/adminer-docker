import type { Cell, Column, System } from "@/client/api/generated/model";
import { quoteName } from "@/client/table-data/cell-functions";
import { isJson } from "@/client/table-data/format-json";
import { NO_SCHEMA } from "@/client/table-data/referenced-table";

export type CopyFormat = "csv" | "json" | "insert";
type CopiedField = Pick<Column, "name" | "kind">;
export type CopiedColumn<Field extends CopiedField = CopiedField> = { column: Field; index: number };
type CopiedTable = { system: System; schema: string; table: string };
type Rows = readonly (readonly (Cell | null)[])[];

const PLAIN_NUMBER = /^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:e[-+]?\d+)?$/i;
const MYSQL_NUMBER_LENGTH = 30;
const MYSQL_BINARY = /^0x(?:[\da-f]{2})*$/i;
const MYSQL_GEOMETRY = /^(?:geometry|point|linestring|polygon|multi\w+|geom(?:etry)?collection)\b/i;
const SQLITE_BLOB = /^x'(?:[\da-f]{2})*'$/i;
const SQLITE_UNTYPED = /^(?:any)?$/i;

const quoteCsv = (text: string) =>
  text === "" || /[",\r\n]|^\s|\s$/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
const quoteText = (text: string) => `'${text.replaceAll("'", "''")}'`;

const escapeText = (text: string) => text.replaceAll("\\", "\\\\").replaceAll("\r", "\\r");

const isBareValue = ({ kind }: CopiedField, text: string) =>
  (kind === "number" && PLAIN_NUMBER.test(text)) || (kind === "boolean" && /^(?:true|false)$/.test(text));

export function toCsv(columns: readonly CopiedColumn[], rows: Rows): string {
  const lines = rows.map((row) => columns.map(({ index }) => (row[index] ? quoteCsv(row[index].text) : "")).join(","));
  return [columns.map(({ column }) => quoteCsv(column.name)).join(","), ...lines].join("\n");
}

export function toJson(columns: readonly CopiedColumn[], rows: Rows): string {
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

function mysqlLiteral({ kind, type }: Column, text: string): string {
  const quoted = quoteText(escapeText(text).replaceAll("\0", "\\0"));
  if (kind === "binary" && MYSQL_BINARY.test(text)) return `X'${text.slice(2)}'`;
  if (kind !== "other") return quoted;
  if (/^bit\b/i.test(type)) return `b'${text}'`;
  if (!MYSQL_GEOMETRY.test(type)) return quoted;
  const [, srid, shape = text] = /^SRID=(\d+);(.*)$/s.exec(text) ?? [];
  return `ST_GeomFromText(${quoteText(shape)}${srid ? `, ${srid}` : ""})`;
}

function sqliteLiteral({ kind, type }: Column, text: string): string {
  if (kind !== "text" && SQLITE_BLOB.test(text)) return `X${text.slice(1)}`;
  if (kind === "number" && /^-?inf$/.test(text)) return text.replace("inf", "9e999");
  if (kind === "other" && SQLITE_UNTYPED.test(type) && PLAIN_NUMBER.test(text)) return text;
  let kept = text;
  const calls: { mark: string; code: number }[] = [];
  for (const code of [13, 0]) {
    const character = String.fromCharCode(code);
    if (!text.includes(character)) continue;
    let mark = `<${code}>`;
    while (text.includes(mark)) mark = mark.replace(">", "+>");
    kept = kept.replaceAll(character, mark);
    calls.push({ mark, code });
  }
  return calls.reduce((inner, { mark, code }) => `replace(${inner}, '${mark}', char(${code}))`, quoteText(kept));
}

const postgresLiteral = (text: string) => (text.includes("\r") ? `E${quoteText(escapeText(text))}` : quoteText(text));

function literal(column: Column, system: System, text: string): string {
  const isTooLong = system === "mysql" && text.length > MYSQL_NUMBER_LENGTH;
  if (isBareValue(column, text) && !isTooLong) return text;
  if (system === "mysql") return mysqlLiteral(column, text);
  return system === "sqlite" ? sqliteLiteral(column, text) : postgresLiteral(text);
}

function toInsert({ system, schema, table }: CopiedTable, columns: readonly CopiedColumn<Column>[], rows: Rows) {
  const written = columns.filter(({ column }) => !column.generated);
  const values = rows.map((row) => {
    const items = written.map(({ column, index }) => {
      const cell = row[index];
      return cell ? literal(column, system, cell.text) : "NULL";
    });
    return `  (${items.join(", ")})`;
  });
  const names = written.map(({ column }) => quoteName(column.name, system)).join(", ");
  const path = [...(schema === NO_SCHEMA ? [] : [schema]), table].map((name) => quoteName(name, system)).join(".");
  return `INSERT INTO ${path} (${names}) VALUES\n${values.join(",\n")};`;
}

export function writeRows(
  format: CopyFormat,
  table: CopiedTable,
  columns: readonly CopiedColumn<Column>[],
  rows: Rows,
): string {
  if (format === "csv") return toCsv(columns, rows);
  return format === "json" ? toJson(columns, rows) : toInsert(table, columns, rows);
}
