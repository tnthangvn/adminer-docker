import type { Column, ColumnKind, System } from "@/client/api/generated/model";

export type CellFunction = "now" | "today" | "uuid" | "increase" | "decrease" | "sql";
export type EditMode = "new" | "edit" | "bulk";
type MadeKind = "timestamp" | "time" | "date" | "uuid";

export const MAX_EXPRESSION_LENGTH = 10_000;

const FUNCTIONS: Partial<Record<ColumnKind, CellFunction[]>> = {
  timestamp: ["now"],
  time: ["now"],
  date: ["today"],
  uuid: ["uuid"],
  text: ["uuid"],
  number: ["increase", "decrease"],
};

const SQL: Partial<Record<System, Record<MadeKind, string>>> = {
  postgresql: { timestamp: "now()", time: "localtime", date: "current_date", uuid: "gen_random_uuid()" },
  mysql: { timestamp: "NOW()", time: "CURTIME()", date: "CURDATE()", uuid: "UUID()" },
  sqlite: { timestamp: "CURRENT_TIMESTAMP", time: "CURRENT_TIME", date: "CURRENT_DATE", uuid: "" },
};

export function functionsFor({ kind }: Column, system: System, mode: EditMode): CellFunction[] {
  const fitting = (FUNCTIONS[kind] ?? []).filter((name) => {
    if (name === "increase" || name === "decrease") return mode !== "new";
    return mode !== "bulk" || !isMadeHere(name, system);
  });
  return [...fitting, "sql"];
}

export const isMadeHere = (name: CellFunction, system: System) => name === "uuid" && system === "sqlite";

export function newUuid(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6]! & 0x0f) | 0x40;
  bytes[8] = (bytes[8]! & 0x3f) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  return hex.replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, "$1-$2-$3-$4-$5");
}

export function quoteName(name: string, system: System): string {
  const quote = system === "mysql" ? "`" : '"';
  return quote + name.replaceAll(quote, quote + quote) + quote;
}

export function functionSql(column: Column, system: System, name: CellFunction, text: string): string {
  if (name === "sql") return text;
  if (name === "increase") return `${quoteName(column.name, system)} + ${text.trim()}`;
  if (name === "decrease") return `${quoteName(column.name, system)} - ${text.trim()}`;
  return SQL[system]?.[name === "uuid" ? name : (column.kind as MadeKind)] ?? "";
}
