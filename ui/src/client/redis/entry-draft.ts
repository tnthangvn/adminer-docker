import type { RedisEntry, RedisKeyType, RedisText } from "@/client/api/redis";
import { idOf } from "@/client/redis/redis-text";

export type EntryDraft = { field: string; value: string; score: string };
export type EntryProblem = "score";

export const EMPTY_ENTRY: EntryDraft = { field: "", value: "", score: "" };
export const EDITABLE_TYPES = ["string", "hash", "list", "set", "zset", "stream"] as const;

export const hasFields = (type: RedisKeyType) => type === "hash" || type === "stream";
export const hasScores = (type: RedisKeyType) => type === "zset";

export const utf8 = (text: string): RedisText => ({ text, encoding: "utf8" });

export const draftOfEntry = ({ field, value, score }: RedisEntry): EntryDraft => ({
  field: field?.text ?? "",
  value: value.text,
  score: score ?? "",
});

export const isSameEntry = (one: EntryDraft, other: EntryDraft) =>
  one.field === other.field && one.value === other.value && one.score === other.score;

export const canEdit = (type: RedisKeyType, { value, truncated }: RedisEntry) =>
  type !== "stream" && value.encoding === "utf8" && !truncated;

export const canRemove = (type: RedisKeyType, { truncated }: RedisEntry) =>
  type !== "string" && !(truncated && (type === "set" || type === "zset"));

export function problemOfEntry(type: RedisKeyType, { score }: EntryDraft): EntryProblem | undefined {
  if (!hasScores(type) || /^[+-]?inf$/i.test(score)) return undefined;
  return score === "" || !Number.isFinite(Number(score)) ? "score" : undefined;
}

export const newEntry = (type: RedisKeyType, { field, value, score }: EntryDraft): RedisEntry => ({
  field: hasFields(type) ? utf8(field) : null,
  value: utf8(value),
  score: hasScores(type) ? score : null,
  id: null,
  truncated: false,
});

export function changeOfEntry(type: RedisKeyType, entry: RedisEntry, draft: EntryDraft) {
  const changed = { ...newEntry(type, draft), field: entry.field ?? null };
  const isRenamed = (type === "set" || type === "zset") && draft.value !== entry.value.text;
  const original = [entry];
  return isRenamed ? { original, put: [], add: [changed], remove: [entry] } : { original, put: [changed], remove: [] };
}

export function isSameItem(type: RedisKeyType, one: RedisEntry, other: RedisEntry): boolean {
  if (type === "string") return true;
  if (type === "stream") return one.id === other.id;
  const nameOf = ({ field, value }: RedisEntry) => idOf(type === "hash" || type === "list" ? (field ?? value) : value);
  return nameOf(one) === nameOf(other);
}
