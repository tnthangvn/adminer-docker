import type { Statement } from "@/client/sql/statements";

const SPACE = /[ \t\n\f\r]+/y;
const LINE_COMMENT = /--[^\n]*/y;
const BLOCK_COMMENT = /\/\*[\s\S]*?(?:\*\/|$)/y;
const WORD = /[\w$\u0080-\uffff]+/y;
const QUOTED = [/'[^']*(?:'|$)/y, /"[^"]*(?:"|$)/y, /`[^`]*(?:`|$)/y, /\[[^\]]*(?:\]|$)/y];
const CREATE_TRIGGER = /^(?:EXPLAIN (?:QUERY PLAN )?)?CREATE (?:TEMP(?:ORARY)? )?TRIGGER /;
const KEPT_WORDS = 6;

export function splitSqlite(sql: string): Statement[] {
  const statements: Statement[] = [];
  let position = 0;
  let start = -1;
  let words = "";
  let wordCount = 0;
  let previous: "semicolon" | "end" | "other" = "other";

  const read = (pattern: RegExp) => {
    pattern.lastIndex = position;
    const found = pattern.exec(sql)?.[0];
    if (found) position += found.length;
    return found;
  };

  while (position < sql.length) {
    if (read(SPACE) || read(LINE_COMMENT) || read(BLOCK_COMMENT)) continue;
    if (sql[position] === ";") {
      position += 1;
      if (previous !== "end" && CREATE_TRIGGER.test(words)) {
        previous = "semicolon";
        continue;
      }
      if (start >= 0) statements.push({ from: start, to: position });
      start = -1;
      words = "";
      wordCount = 0;
      previous = "other";
      continue;
    }
    if (start < 0) start = position;
    const word = read(WORD)?.toUpperCase();
    if (word) {
      previous = previous === "semicolon" && word === "END" ? "end" : "other";
      if (wordCount < KEPT_WORDS) words += `${word} `;
      wordCount += 1;
      continue;
    }
    previous = "other";
    if (!QUOTED.some(read)) position += 1;
  }
  if (start >= 0) statements.push({ from: start, to: sql.trimEnd().length });
  return statements;
}
