import { expect, test } from "vitest";
import { formatJson } from "@/client/table-data/format-json";

test("indents without changing any value", () => {
  const text = '{"id":12345678901234567890,"price":1.10,"tags":["a, {b}","\\"c\\\\"],"none":{},"empty":[],"on":true}';
  const formatted = formatJson(text);
  expect(formatted).toBe(`{
  "id": 12345678901234567890,
  "price": 1.10,
  "tags": [
    "a, {b}",
    "\\"c\\\\"
  ],
  "none": {},
  "empty": [],
  "on": true
}`);
  expect(JSON.parse(formatted)).toEqual(JSON.parse(text));
});

test("leaves text that is not JSON alone", () => {
  expect(formatJson('{"cut": "of')).toBe('{"cut": "of');
});

test("handles a long string", () => {
  const text = JSON.stringify({ text: "x\n".repeat(500_000) });
  expect(JSON.parse(formatJson(text))).toEqual(JSON.parse(text));
});
