import type { ExportFormat, ExportRequest, TableKind } from "@/client/api/generated/model";

export const EXPORT_FORMATS = ["sql", "csv", "tsv", "json"] as const satisfies ExportFormat[];

export type ExportTable = { name: string; kind: TableKind };
export type ExportChoice = {
  everything: boolean;
  structure: ReadonlySet<string>;
  data: ReadonlySet<string>;
  format: ExportFormat;
  gzip: boolean;
  dropExisting: boolean;
};

export function hasDataIn(format: ExportFormat, kind: TableKind): boolean {
  return format !== "sql" || kind === "table" || kind === "partitionedTable";
}

export function chosenTables(tables: ExportTable[], { format, structure, data }: ExportChoice) {
  return tables
    .map(({ name, kind }) => ({
      name,
      structure: format === "sql" && structure.has(name),
      data: hasDataIn(format, kind) && data.has(name),
    }))
    .filter((table) => table.structure || table.data);
}

export function isZip({ everything, format }: ExportChoice, tables: number): boolean {
  return format !== "sql" && (everything || tables > 1);
}

export function buildExportRequest(schema: string, tables: ExportTable[], choice: ExportChoice): ExportRequest {
  const { everything, format } = choice;
  const chosen = chosenTables(tables, choice);

  return {
    scope: everything ? { schema, everything } : { schema, tables: chosen },
    format,
    gzip: choice.gzip && !isZip(choice, chosen.length),
    dropExisting: format === "sql" && choice.dropExisting && (everything || chosen.some(({ structure }) => structure)),
  };
}
