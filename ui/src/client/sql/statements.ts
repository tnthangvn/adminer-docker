import { System } from "@/client/api/generated/model";
import { mysqlDelimiterAt, splitMysql } from "@/client/sql/split-mysql";
import { splitPostgresql } from "@/client/sql/split-postgresql";
import { splitSqlite } from "@/client/sql/split-sqlite";

export type Statement = { from: number; to: number };

export function splitStatements(sql: string, system: System): Statement[] {
  if (system === System.mysql) return splitMysql(sql);
  if (system === System.sqlite) return splitSqlite(sql);
  return splitPostgresql(sql);
}

export function takePart(sql: string, { from, to }: Statement, system: System): { sql: string; from: number } {
  const part = sql.slice(from, to);
  const delimiter = system === System.mysql ? mysqlDelimiterAt(sql, from) : ";";
  const command = delimiter === ";" ? "" : `DELIMITER ${delimiter}\n`;
  return { sql: command + part, from: from - command.length };
}

export function statementAt(sql: string, statements: Statement[], position: number): Statement | null {
  const next = statements.findIndex((statement) => position <= statement.to);
  if (next < 0) return statements.at(-1) ?? null;
  const candidate = statements[next]!;
  const before = statements[next - 1];
  const besideBefore = before && position < candidate.from && !sql.slice(before.to, position).includes("\n");
  return besideBefore ? before : candidate;
}

export function databaseOffset(sql: string, position: number): number {
  let offset = 0;
  for (let count = 1; count < position && offset < sql.length; count += 1) {
    offset += sql.codePointAt(offset)! > 0xffff ? 2 : 1;
  }
  return offset;
}
