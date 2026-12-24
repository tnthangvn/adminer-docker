import { readStored, writeStored } from "@/client/storage";

export type HistoryEntry = { sql: string; ranAt: number };

const MAX_ENTRIES = 200;
const MAX_STATEMENT_BYTES = 100_000;
const MAX_HISTORY_LENGTH = 1_000_000;
const MAX_DRAFT_LENGTH = 1_000_000;

const PASSWORD = [
  /\bset\s+password\b/i,
  /\bidentified\s+(?:by|with|via)\b/i,
  /password\b["'`]?\s*(?::=|=>?|:|\()\s*["']/i,
  /\bpassword\b["']?\s*(?:=|:=|=>|:)?\s*(?:(?:e|u&)?'|\$)/i,
  /\bpassword\s*=\s*[^\s,)]/i,
  /:\/\/[^\s/@:]*:[^\s/@]+@/,
];

const historyKey = (scope: string) => `sqlHistory:${scope}`;
const draftKey = (scope: string) => `sqlDraft:${scope}`;

export function holdsPassword(sql: string): boolean {
  return PASSWORD.some((pattern) => pattern.test(sql));
}

export function readHistory(scope: string): HistoryEntry[] {
  try {
    const stored: unknown = JSON.parse(readStored("localStorage", historyKey(scope)) ?? "[]");
    return Array.isArray(stored) ? stored.filter(isEntry) : [];
  } catch {
    return [];
  }
}

function isEntry(value: unknown): value is HistoryEntry {
  const entry = value as Partial<HistoryEntry> | null;
  return typeof entry?.sql === "string" && typeof entry.ranAt === "number";
}

export function addToHistory(scope: string, sql: string, ranAt: number): HistoryEntry[] {
  const entries = readHistory(scope);
  const tooLong = new TextEncoder().encode(sql).length > MAX_STATEMENT_BYTES;
  if (sql.trim() === "" || tooLong || holdsPassword(sql)) return entries;

  let length = 0;
  const kept = [{ sql, ranAt }, ...entries.filter((entry) => entry.sql !== sql)]
    .slice(0, MAX_ENTRIES)
    .filter((entry) => {
      length += entry.sql.length;
      return length <= MAX_HISTORY_LENGTH;
    });
  writeStored("localStorage", historyKey(scope), JSON.stringify(kept));
  return kept;
}

export function clearHistory(scope: string) {
  writeStored("localStorage", historyKey(scope), "[]");
}

export function readDraft(scope: string): string {
  return readStored("localStorage", draftKey(scope)) ?? "";
}

export function writeDraft(scope: string, sql: string) {
  const unsafe = sql.length > MAX_DRAFT_LENGTH || holdsPassword(sql);
  writeStored("localStorage", draftKey(scope), unsafe ? "" : sql);
}
