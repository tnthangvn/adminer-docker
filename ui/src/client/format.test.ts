import { expect, test } from "vitest";
import { formatBytes, formatNumber } from "@/client/format";

test("groups digits the way each language does", () => {
  expect(formatNumber(1234567, "en")).toBe("1,234,567");
  expect(formatNumber(1234567, "vi")).toBe("1.234.567");
});

test.each([
  [0, "0 B", "0 B"],
  [1023, "1,023 B", "1.023 B"],
  [8192, "8 kB", "8 kB"],
  [1024 * 1000, "1,000 kB", "1.000 kB"],
  [1024 * 1024 - 1, "1.0 MB", "1,0 MB"],
  [6.3 * 1024 ** 2, "6.3 MB", "6,3 MB"],
  [1024 ** 3 - 1, "1.0 GB", "1,0 GB"],
  [2.5 * 1024 ** 4, "2.5 TB", "2,5 TB"],
  [5000 * 1024 ** 5, "5,000.0 PB", "5.000,0 PB"],
])("shows %d bytes", (bytes, en, vi) => {
  expect(formatBytes(bytes, "en")).toBe(en);
  expect(formatBytes(bytes, "vi")).toBe(vi);
});
