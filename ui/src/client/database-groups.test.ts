import { expect, test } from "vitest";
import { groupDatabases } from "@/client/database-groups";

test("groups names that start with the same word, largest group first and the rest last", () => {
  const { groups, groupOf } = groupDatabases([
    "crm",
    "port_dev",
    "port_test",
    "shop",
    "Shop-Dev",
    "shop.backup",
    "shop 2026",
    "shopping",
  ]);
  expect(groups).toEqual([
    { key: "shop", name: "shop", size: 4 },
    { key: "port", name: "port", size: 2 },
    { key: "", name: null, size: 2 },
  ]);
  expect(groupOf.get("Shop-Dev")?.key).toBe("shop");
  expect(groupOf.get("shopping")?.key).toBe("");
});

test("puts names without a first word with the rest", () => {
  const { groups } = groupDatabases(["\\", "_a", "-b", ".c", "shop-1"]);
  expect(groups).toEqual([{ key: "", name: null, size: 5 }]);
});

test("writes a group the way its names do, in small letters when they differ", () => {
  const { groups } = groupDatabases(["Farm Main", "farm-dev", "HR-1", "HR-2"]);
  expect(groups.map(({ key, name }) => [key, name])).toEqual([
    ["farm", "farm"],
    ["hr", "HR"],
  ]);
});

test("keeps a group called like the rest apart from it", () => {
  const { groups } = groupDatabases(["other_1", "other_2", "x"]);
  expect(groups.map(({ key, name }) => [key, name])).toEqual([
    ["other", "other"],
    ["", null],
  ]);
});
