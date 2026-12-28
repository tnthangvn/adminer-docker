import type { ExportFormat, ExportRequest, ExportScope, TableKind } from "@/client/api/generated/model";

export const EXPORT_FORMATS = ["sql", "csv", "tsv", "json"] as const satisfies ExportFormat[];
export const FORMATS_WITH_DUMP = [...EXPORT_FORMATS, "dump"] as const satisfies ExportFormat[];

export type ExportTable = { name: string; kind: TableKind };
export type ExportReach = "database" | "everything" | "chosen";
export type ExportChoice = {
  reach: ExportReach;
  structure: ReadonlySet<string>;
  data: ReadonlySet<string>;
  format: ExportFormat;
  gzip: boolean;
  dropExisting: boolean;
};

export const hasStructureIn = (format: ExportFormat) => format === "sql" || format === "dump";

export const reachesFor = (format: ExportFormat): ExportReach[] =>
  format === "dump" ? ["database", "everything", "chosen"] : ["everything", "chosen"];

export function hasDataIn(format: ExportFormat, kind: TableKind): boolean {
  return !hasStructureIn(format) || kind === "table" || kind === "partitionedTable";
}

export function withFormat(choice: ExportChoice, format: ExportFormat): ExportChoice {
  const isKept = choice.reach === "chosen" || (choice.format === "dump") === (format === "dump");
  return { ...choice, format, reach: isKept ? choice.reach : reachesFor(format)[0]! };
}

export function chosenTables(tables: ExportTable[], { format, structure, data }: ExportChoice) {
  return tables
    .map(({ name, kind }) => ({
      name,
      structure: hasStructureIn(format) && structure.has(name),
      data: hasDataIn(format, kind) && data.has(name),
    }))
    .filter((table) => table.structure || table.data);
}

export function isZip({ reach, format }: ExportChoice, tables: number): boolean {
  return !hasStructureIn(format) && (reach !== "chosen" || tables > 1);
}

export function buildExportScope(schema: string, tables: ExportTable[], choice: ExportChoice): ExportScope {
  if (choice.reach === "database") return { schema, wholeDatabase: true };
  if (choice.reach === "everything") return { schema, everything: true };
  return { schema, tables: chosenTables(tables, choice) };
}

export function buildExportRequest(schema: string, tables: ExportTable[], choice: ExportChoice): ExportRequest {
  const { format } = choice;
  const scope = buildExportScope(schema, tables, choice);
  const makesTables = !scope.tables || scope.tables.some(({ structure }) => structure);

  return {
    scope,
    format,
    gzip: choice.gzip && format !== "dump" && !isZip(choice, scope.tables?.length ?? 0),
    dropExisting: format === "sql" && choice.dropExisting && makesTables,
  };
}
