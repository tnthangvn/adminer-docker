import { expect, test } from "vitest";
import { hasMixedLineBreaks, keepLineBreaks } from "@/client/line-breaks";

test.each([
  ["a\r\nb\r\n", "a\nb\nc\n", "a\r\nb\r\nc\r\n"],
  ["a\r\nb", "a\r\nb", "a\r\nb"],
  ["a\rb", "a\nb\n", "a\rb\r"],
  ["a\nb", "a\n\nb", "a\n\nb"],
  ["one line", "two\nlines", "two\nlines"],
  ["a\r\nb\nc", "a\nb\nc!", "a\nb\nc!"],
  [null, "a\nb", "a\nb"],
])("text that was %j and is typed as %j is saved as %j", (original, typed, saved) => {
  expect(keepLineBreaks(original, typed)).toBe(saved);
});

test("tells when a text mixes kinds of line breaks", () => {
  expect(["a\r\nb\nc", "a\rb\r\n", "a\r\nb\r\n", "a\n", ""].map(hasMixedLineBreaks)).toEqual([
    true,
    true,
    false,
    false,
    false,
  ]);
});
