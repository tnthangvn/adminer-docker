import type { Cell, ResultColumn, StatementResult } from "@/client/api/generated/model";
import { databaseOffset } from "@/client/sql/statements";
import { toCsv, toJson } from "@/client/table-data/copy-rows";

export type ResultRows = { columns: ResultColumn[]; rows: (Cell | null)[][] };
export type ResultFormat = "csv" | "json";

export function marksOf({ sql, from }: { sql: string; from: number }, results: StatementResult[]) {
  let searched = 0;
  return results.flatMap(({ sql: statement, error }) => {
    const start = sql.indexOf(statement, searched);
    if (start < 0) return [];
    searched = start + statement.length;
    if (error?.position == null) return [];
    return { from: from + start + databaseOffset(statement, error.position), message: error.message };
  });
}

export function withUniqueNames(columns: ResultColumn[]): ResultColumn[] {
  const taken = new Set(columns.map(({ name }) => name));
  const used = new Set<string>();
  return columns.map((column) => {
    let { name } = column;
    for (let copy = 2; used.has(name); copy += 1) {
      const next = `${column.name} (${copy})`;
      if (!taken.has(next)) name = next;
    }
    used.add(name);
    return { ...column, name };
  });
}

export function writeResult(format: ResultFormat, { columns, rows }: ResultRows): string {
  const isCsv = format === "csv";
  const named = (isCsv ? columns : withUniqueNames(columns)).map((column, index) => ({ column, index }));
  return isCsv ? toCsv(named, rows) : toJson(named, rows);
}
