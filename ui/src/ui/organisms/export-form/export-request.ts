import type { TableKind } from "@/client/api/generated/model";

export const EXPORT_FORMATS = ["sql", "csv", "tsv", "json"] as const;
export type ExportFormat = (typeof EXPORT_FORMATS)[number];

export type ExportTable = { name: string; kind: TableKind };
export type ExportRequest = {
  scope: { schema: string; tables: { name: string; structure: boolean; data: boolean }[] };
  format: ExportFormat;
  gzip: boolean;
  dropExisting: boolean;
};
export type ExportChoice = {
  structure: ReadonlySet<string>;
  data: ReadonlySet<string>;
  format: ExportFormat;
  gzip: boolean;
  dropExisting: boolean;
};

export function hasDataIn(format: ExportFormat, kind: TableKind): boolean {
  return format !== "sql" || kind === "table" || kind === "partitionedTable";
}

export function buildExportRequest(schema: string, tables: ExportTable[], choice: ExportChoice): ExportRequest {
  const { format } = choice;
  const chosen = tables
    .map(({ name, kind }) => ({
      name,
      structure: format === "sql" && choice.structure.has(name),
      data: hasDataIn(format, kind) && choice.data.has(name),
    }))
    .filter(({ structure, data }) => structure || data);

  return {
    scope: { schema, tables: chosen },
    format,
    gzip: choice.gzip && !isZip(format, chosen.length),
    dropExisting: format === "sql" && choice.dropExisting && chosen.some(({ structure }) => structure),
  };
}

export function isZip(format: ExportFormat, tables: number): boolean {
  return format !== "sql" && tables > 1;
}
