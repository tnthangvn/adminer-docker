import { expect, test } from "vitest";
import { idOf, textOf } from "@/client/redis/redis-text";

test.each([
  { text: "user:1", encoding: "utf8" },
  { text: "", encoding: "utf8" },
  { text: "two\nlines", encoding: "utf8" },
  { text: "/wAB", encoding: "base64" },
] as const)("reads back $encoding $text", (text) => {
  expect(textOf(idOf(text))).toEqual(text);
});

test("ignores an address that names no key", () => {
  expect(textOf(null)).toBeUndefined();
  expect(textOf("user:1")).toBeUndefined();
});
