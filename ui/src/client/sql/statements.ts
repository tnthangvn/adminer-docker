export type Statement = { from: number; to: number };

const SPACE = /\s+/uy;
const LINE_COMMENT = /--[^\n]*/uy;
const WORD = /[\p{L}_][\p{L}\p{N}_$]*/uy;
const DOLLAR_QUOTE = /\$(?:[\p{L}_][\p{L}\p{N}_]*)?\$/uy;
const PLAIN_STRING = /'[^']*(?:'|$)/uy;
const ESCAPE_STRING = /'(?:[^'\\]|\\[\s\S]|'')*(?:'|$)/uy;
const QUOTED_NAME = /"[^"]*(?:"|$)/uy;
const NUMBER = /\d[\p{L}\p{N}_.]*/uy;
const COPY_END = /^\\\.[ \t\r]*$/gmu;

export function splitStatements(sql: string): Statement[] {
  const statements: Statement[] = [];
  let position = 0;
  let start = -1;
  let parentheses = 0;
  let atomicDepth = 0;
  let words: string[] = [];
  let copiesFromInput = false;

  const read = (pattern: RegExp) => {
    pattern.lastIndex = position;
    const found = pattern.exec(sql)?.[0];
    if (found) position += found.length;
    return found;
  };
  const finish = (to: number) => {
    if (start >= 0) statements.push({ from: start, to });
    start = -1;
    parentheses = 0;
    atomicDepth = 0;
    words = [];
    copiesFromInput = false;
  };
  const noteWord = (word: string) => {
    const before = words.at(-1);
    if (atomicDepth > 0) {
      if (word === "case") atomicDepth += 1;
      if (word === "end") atomicDepth -= 1;
    } else if (word === "atomic" && before === "begin") atomicDepth = 1;
    if (words[0] === "copy" && before === "from" && word === "stdin") copiesFromInput = true;
    words = words.length ? [words[0]!, word] : [word];
  };

  while (position < sql.length) {
    if (read(SPACE) || read(LINE_COMMENT)) continue;
    if (sql.startsWith("/*", position)) {
      position = blockCommentEnd(sql, position);
      continue;
    }
    if (sql[position] === ";" && parentheses === 0 && atomicDepth === 0) {
      position += 1;
      if (copiesFromInput) {
        COPY_END.lastIndex = position;
        const end = COPY_END.exec(sql);
        position = end ? end.index + end[0].length : sql.length;
      }
      finish(position);
      continue;
    }

    if (start < 0) start = position;
    const word = read(WORD);
    if (word) {
      noteWord(word.toLowerCase());
      if (/^e$/i.test(word)) read(ESCAPE_STRING);
      continue;
    }
    const quote = read(DOLLAR_QUOTE);
    if (quote) {
      const end = sql.indexOf(quote, position);
      position = end < 0 ? sql.length : end + quote.length;
      continue;
    }
    if (read(PLAIN_STRING) || read(QUOTED_NAME) || read(NUMBER)) continue;
    if (sql[position] === "(") parentheses += 1;
    if (sql[position] === ")") parentheses = Math.max(0, parentheses - 1);
    position += 1;
  }
  finish(sql.trimEnd().length);
  return statements;
}

function blockCommentEnd(sql: string, from: number): number {
  const edge = /\/\*|\*\//g;
  edge.lastIndex = from;
  let depth = 0;
  for (let found = edge.exec(sql); found; found = edge.exec(sql)) {
    depth += found[0] === "/*" ? 1 : -1;
    if (depth === 0) return edge.lastIndex;
  }
  return sql.length;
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
