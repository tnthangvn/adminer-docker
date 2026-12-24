export type ImportFormat = "sql" | "csv" | "tsv";

const EXTENSIONS: [RegExp, ImportFormat][] = [
  [/\.sql(?:\.gz)?$/i, "sql"],
  [/\.csv(?:\.gz)?$/i, "csv"],
  [/\.tsv(?:\.gz)?$/i, "tsv"],
];

export const ACCEPTED_FILES = ".sql,.gz,.csv,.tsv";

export function formatOf(fileName: string): ImportFormat | null {
  return EXTENSIONS.find(([pattern]) => pattern.test(fileName))?.[1] ?? null;
}

export function tableNamedLike(fileName: string, tables: string[]): string {
  const base = fileName.replace(/\.[^.]+(?:\.gz)?$/i, "").toLowerCase();
  return tables.find((name) => name.toLowerCase() === base) ?? "";
}
