import { expect, test } from "vitest";
import { tablesPath } from "@/client/paths";

test("encodes names so a reload never looks like a file or another path", () => {
  expect(tablesPath("k1", "a/b c%", "v1.2")).toBe("/c/k1/a%2Fb%20c%25/v1%2E2");
});
