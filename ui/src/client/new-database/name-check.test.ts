import { expect, test } from "vitest";
import { findNameProblem, quotedName } from "@/client/new-database/name-check";

const kindOf = (...input: Parameters<typeof findNameProblem>) => findNameProblem(...input)?.kind;

test("finds a missing name", () => {
  expect(kindOf("", "postgresql")).toBe("required");
  expect(kindOf("  ", "mysql")).toBe("required");
});

test("measures PostgreSQL names in bytes and MySQL names in characters", () => {
  expect(kindOf("a".repeat(63), "postgresql")).toBeUndefined();
  expect(findNameProblem("đ".repeat(32), "postgresql")).toEqual({ kind: "bytes", length: 64, limit: 63 });
  expect(kindOf("đ".repeat(64), "mysql")).toBeUndefined();
  expect(findNameProblem("đ".repeat(65), "mysql")).toEqual({ kind: "characters", length: 65, limit: 64 });
});

test("finds a name that is taken, by the rules of the server", () => {
  const names = ["Shop"];
  expect(kindOf("Shop", "postgresql", { names, ignoresCase: false })).toBe("taken");
  expect(kindOf("shop", "postgresql", { names, ignoresCase: false })).toBeUndefined();
  expect(kindOf("shop", "mysql", { names, ignoresCase: true })).toBe("taken");
});

test("refuses what only MySQL refuses", () => {
  expect(kindOf("shop ", "mysql")).toBe("endSpace");
  expect(kindOf("shop 😀", "mysql")).toBe("unsupported");
  expect(kindOf("shop 😀 ", "postgresql")).toBeUndefined();
});

test("shows the name in quotes when SQL needs them", () => {
  for (const name of ["shop", "_shop$1"]) expect(quotedName(name, "postgresql")).toBeUndefined();
  expect(quotedName('Shop "A"', "postgresql")).toBe('"Shop ""A"""');
  for (const name of ["1shop", "order", "a.b", "bán"]) expect(quotedName(name, "postgresql")).toBe(`"${name}"`);
  for (const name of ["Shop", "1shop"]) expect(quotedName(name, "mysql")).toBeUndefined();
  expect(quotedName("a `b`", "mysql")).toBe("`a ``b```");
  for (const name of ["12", "order", "a-b"]) expect(quotedName(name, "mysql")).toBe(`\`${name}\``);
});
