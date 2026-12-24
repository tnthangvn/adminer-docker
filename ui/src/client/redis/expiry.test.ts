import { expect, test } from "vitest";
import { readExpiry } from "@/client/redis/expiry";

test("reads a time in its unit", () => {
  expect(readExpiry({ amount: "90", unit: "second" })).toEqual({ ttlMs: 90_000 });
  expect(readExpiry({ amount: "2", unit: "day" })).toEqual({ ttlMs: 172_800_000 });
});

test.each(["", "0", "000"])("%j is too short", (amount) => {
  expect(readExpiry({ amount, unit: "hour" })).toEqual({ problem: "tooShort" });
});

test("refuses a time the server cannot store", () => {
  expect(readExpiry({ amount: "104249991375", unit: "day" })).toEqual({ problem: "tooLong" });
});
