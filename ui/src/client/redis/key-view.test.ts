import { expect, test } from "vitest";
import { readKeyView, writeKeyView } from "@/client/redis/key-view";

test("the address keeps the search, the type and the open key", () => {
  const view = { search: "cart:* &x", type: "hash", key: { text: "a=1\n", encoding: "utf8" }, isNew: false } as const;
  expect(readKeyView(writeKeyView(view))).toEqual(view);
});

test("an empty view leaves the address clean, and unknown parts are ignored", () => {
  const empty = { search: "", type: null, key: undefined, isNew: false };
  expect(writeKeyView(empty)).toBe("");
  expect(readKeyView("?type=table&key=cart")).toEqual(empty);
});

test("an open key wins over a new one", () => {
  const view = { search: "", type: null, key: undefined, isNew: true };
  expect(readKeyView(writeKeyView(view))).toEqual(view);
  expect(readKeyView("?new=&key=utf8:cart")).toMatchObject({ key: { text: "cart" }, isNew: false });
});
