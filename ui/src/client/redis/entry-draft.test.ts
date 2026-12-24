import { expect, test } from "vitest";
import type { RedisEntry } from "@/client/api/redis";
import { canEdit, canRemove, changeOfEntry, newEntry, problemOfEntry } from "@/client/redis/entry-draft";

const entry = (values: Partial<RedisEntry> = {}): RedisEntry => ({
  field: null,
  value: { text: "old", encoding: "utf8" },
  score: null,
  id: null,
  truncated: false,
  ...values,
});
const draft = { field: " f ", value: " v\n", score: "-1.5e3" };
const text = (value: string) => ({ text: value, encoding: "utf8" });

test("keeps spaces and line breaks, and sends only what the type has", () => {
  expect(newEntry("hash", draft)).toMatchObject({ field: text(" f "), value: text(" v\n"), score: null });
  expect(newEntry("zset", draft)).toMatchObject({ field: null, value: text(" v\n"), score: "-1.5e3" });
  expect(newEntry("list", draft)).toMatchObject({ field: null, score: null });
});

test("changing a set member removes the old one, changing only its score does not", () => {
  const member = entry({ score: "1" });
  expect(changeOfEntry("set", entry(), draft).remove).toEqual([entry()]);
  expect(changeOfEntry("zset", member, { field: "", value: "old", score: "2" })).toEqual({
    original: [member],
    put: [entry({ score: "2" })],
    remove: [],
  });
});

test("an edited hash field or list item stays where it was, even with a binary name", () => {
  const field = { text: "/wA=", encoding: "base64" } as const;
  expect(changeOfEntry("hash", entry({ field }), draft)).toMatchObject({ put: [{ field }], remove: [] });
});

test.each([
  ["", "score"],
  ["-", "score"],
  ["1e999", "score"],
  ["0", undefined],
  ["-1.5e3", undefined],
  ["inf", undefined],
])("score %j has the problem %s", (score, problem) => {
  expect(problemOfEntry("zset", { ...draft, score })).toBe(problem);
  expect(problemOfEntry("set", { ...draft, score })).toBeUndefined();
});

test("binary, cut and stream values cannot be edited as text", () => {
  expect(canEdit("hash", entry())).toBe(true);
  expect(canEdit("hash", entry({ value: { text: "/wA=", encoding: "base64" } }))).toBe(false);
  expect(canEdit("string", entry({ truncated: true }))).toBe(false);
  expect(canEdit("stream", entry({ id: "1-0" }))).toBe(false);
});

test("a cut member cannot be removed, because its full value is unknown", () => {
  expect(canRemove("set", entry({ truncated: true }))).toBe(false);
  expect(canRemove("hash", entry({ truncated: true }))).toBe(true);
  expect(canRemove("string", entry())).toBe(false);
});
