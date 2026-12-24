export type ImportFormat = "sql" | "csv" | "tsv";

const EXTENSIONS: [RegExp, ImportFormat][] = [
  [/\.sql(?:\.gz)?$/i, "sql"],
  [/\.csv$/i, "csv"],
  [/\.tsv$/i, "tsv"],
];

export const ACCEPTED_FILES = ".sql,.gz,.csv,.tsv";

export function formatOf(fileName: string): ImportFormat | null {
  return EXTENSIONS.find(([pattern]) => pattern.test(fileName))?.[1] ?? null;
}

export function tableNamedLike(fileName: string, tables: string[]): string {
  const base = fileName.replace(/\.[^.]+$/, "").toLowerCase();
  return tables.find((name) => name.toLowerCase() === base) ?? "";
}
