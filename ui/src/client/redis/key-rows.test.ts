import { expect, test } from "vitest";
import type { RedisKey } from "@/client/api/redis";
import { flatRows, groupedRows, mergeKeys } from "@/client/redis/key-rows";

const key = (text: string, encoding: "utf8" | "base64" = "utf8"): RedisKey => ({
  key: { text, encoding },
  type: "string",
});
const labels = (keys: RedisKey[], ...open: string[]) =>
  groupedRows(keys, new Set(open)).map(
    ({ kind, depth, label }) => `${"-".repeat(depth)}${label}${kind === "group" ? "*" : ""}`,
  );

test("merges pages, drops repeats and sorts by name", () => {
  const merged = mergeKeys([{ keys: [key("b:10"), key("a")] }, { keys: [key("b:9"), key("a")] }]);
  expect(flatRows(merged).map(({ label }) => label)).toEqual(["a", "b:9", "b:10"]);
});

test("groups keys that share a prefix and leaves the others alone", () => {
  const keys = [key("cart:1"), key("cart:2"), key("motd"), key("solo:1")];
  expect(labels(keys)).toEqual(["cart:*", "motd", "solo:1"]);
  expect(labels(keys, "cart:")).toEqual(["cart:*", "-1", "-2", "motd", "solo:1"]);
});

test("joins levels that hold a single group", () => {
  const keys = [key("app:cache:a:1"), key("app:cache:b")];
  expect(labels(keys, "app:cache:")).toEqual(["app:cache:*", "-a:1", "-b"]);
});

test("keeps a key whose name is the prefix itself", () => {
  expect(labels([key("a:"), key("a:b")], "a:")).toEqual(["a:*", "-a:", "-b"]);
});

test("does not split binary names", () => {
  expect(labels([key("YTpi", "base64"), key("YTpj", "base64")])).toEqual(["YTpi", "YTpj"]);
});

test("a group knows every key under it", () => {
  const [group] = groupedRows([key("a:b:1"), key("a:b:2"), key("a:c")], new Set());
  expect(group?.kind === "group" && group.ids).toEqual(["utf8:a:b:1", "utf8:a:b:2", "utf8:a:c"]);
});
