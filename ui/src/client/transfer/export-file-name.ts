import type { ExportRequest } from "@/client/api/generated/model";

const NOT_IN_FILE_NAMES = /[\p{Cc}\\/:*?"<>|]/gu;

export const safeFileName = (text: string) => text.replace(NOT_IN_FILE_NAMES, "_");

export function exportFileName({ scope, format, gzip }: ExportRequest, place = scope.schema): string {
  const tables = scope.everything ? [] : (scope.tables ?? []);
  const subject = safeFileName(tables.length === 1 ? tables[0]!.name : place);
  if (format !== "sql" && tables.length !== 1) return `${subject}.zip`;
  return `${subject}.${format}${gzip ? ".gz" : ""}`;
}
