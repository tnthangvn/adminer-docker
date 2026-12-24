import { expect, test } from "vitest";
import { patternOf } from "@/client/redis/key-pattern";

test.each([
  ["", ""],
  ["cart", "*cart*"],
  [" a ", "* a *"],
  ["a\\b", "*a\\\\b*"],
  ["cart:*", "cart:*"],
  ["user:?", "user:?"],
  ["user:[ab]", "user:[ab]"],
])("%j is searched as %j", (typed, pattern) => {
  expect(patternOf(typed)).toBe(pattern);
});
