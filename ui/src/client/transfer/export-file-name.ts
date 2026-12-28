import type { ExportRequest } from "@/client/api/generated/model";

const NOT_IN_FILE_NAMES = /[\p{Cc}\\/:*?"<>|]/gu;

export const safeFileName = (text: string) => text.replace(NOT_IN_FILE_NAMES, "_");

function withEnding(subject: string, { scope, format, gzip }: ExportRequest): string {
  const tables = scope.everything ? [] : (scope.tables ?? []);
  if (format !== "sql" && format !== "dump" && tables.length !== 1) return `${subject}.zip`;
  return `${subject}.${format}${gzip ? ".gz" : ""}`;
}

export function exportFileName(request: ExportRequest): string {
  const { everything, tables = [], schema } = request.scope;
  return withEnding(safeFileName(!everything && tables.length === 1 ? tables[0]!.name : schema), request);
}

export function datedExportFileName(request: ExportRequest, database: string, time: Date): string {
  const two = (value: number) => String(value).padStart(2, "0");
  const day = `${time.getFullYear()}${two(time.getMonth() + 1)}${two(time.getDate())}`;
  const stamp = `${day}${two(time.getHours())}${two(time.getMinutes())}`;
  return withEnding(`${safeFileName(database)}-${stamp}`, request);
}
