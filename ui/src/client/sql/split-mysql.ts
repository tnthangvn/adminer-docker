import type { Statement } from "@/client/sql/statements";

const DELIMITER_COMMAND = /delimiter(?=[ \t\n\f\r]|$)[^\n]*/iy;
const SPACE = /[ \t\n\f\r]+/y;
const LINE_COMMENT = /(?:#|--(?=[\0- ]|$))[^\n]*/y;
const VERSIONED_COMMENT = /\/\*M?!/y;
const WORD = /[\w\u0080-\uffff]+/y;
const QUOTED = [/'(?:[^'\\]+|\\[\s\S]?)*(?:'|$)/y, /"(?:[^"\\]+|\\[\s\S]?)*(?:"|$)/y, /`[^`]*(?:`|$)/y];

function scan(sql: string): { statements: Statement[]; delimiter: string } {
  const statements: Statement[] = [];
  let delimiter = ";";
  let position = 0;
  let start = -1;
  let isVersioned = false;

  const read = (pattern: RegExp) => {
    pattern.lastIndex = position;
    const found = pattern.exec(sql)?.[0];
    if (found) position += found.length;
    return found;
  };

  while (position < sql.length) {
    const command = start < 0 && read(DELIMITER_COMMAND);
    if (command) {
      delimiter = command.split(/[ \t\f\r]+/)[1] || delimiter;
      continue;
    }
    if (!isVersioned && sql.startsWith(delimiter, position)) {
      position += delimiter.length;
      if (start >= 0) statements.push({ from: start, to: position });
      start = -1;
      continue;
    }
    if (read(SPACE) || read(LINE_COMMENT)) continue;
    const from = position;
    if (read(VERSIONED_COMMENT)) isVersioned = true;
    else if (sql.startsWith("/*", position)) {
      const end = sql.indexOf("*/", position + 2);
      position = end < 0 ? sql.length : end + 2;
      continue;
    } else if (isVersioned && sql.startsWith("*/", position)) {
      isVersioned = false;
      position += 2;
    } else if (!read(WORD) && !QUOTED.some(read)) position += 1;
    if (start < 0) start = from;
  }
  if (start >= 0) statements.push({ from: start, to: sql.trimEnd().length });
  return { statements, delimiter };
}

export const splitMysql = (sql: string): Statement[] => scan(sql).statements;

export const mysqlDelimiterAt = (sql: string, position: number): string => scan(sql.slice(0, position)).delimiter;
