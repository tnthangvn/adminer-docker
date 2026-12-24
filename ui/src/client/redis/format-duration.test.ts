import { expect, test } from "vitest";
import { formatDuration } from "@/client/redis/format-duration";

test.each([
  [400, "< 1 sec"],
  [59_999, "59 sec"],
  [3_600_000, "1 hr"],
  [3_725_000, "1 hr 2 min"],
  [2 * 86_400_000 + 5000, "2 days"],
])("%d ms reads as %s", (milliseconds, text) => {
  expect(formatDuration(milliseconds, "en")).toBe(text);
});

test("uses the language of the app", () => {
  expect(formatDuration(86_400_000 * 3, "vi")).toBe("3 ngày");
});
