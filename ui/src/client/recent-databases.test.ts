import { beforeEach, expect, test } from "vitest";
import type { Connection } from "@/client/api/generated/model";
import { forgetDatabases, recallDatabases, rememberDatabase } from "@/client/recent-databases";

const connection = (fields: Partial<Connection>) =>
  ({ id: "k1", system: "postgresql", server: "db:5432", username: "ann", ...fields }) as Connection;

beforeEach(() => localStorage.clear());

test("keeps the last five databases, the newest first and each one once", () => {
  for (const name of ["a", "b", "c", "d", "e", "a", "f"]) rememberDatabase(connection({}), name);
  expect(recallDatabases(connection({ id: "k2" }))).toEqual(["f", "a", "e", "d", "c"]);
});

test("keeps servers, users and profiles apart", () => {
  rememberDatabase(connection({}), "shop");
  rememberDatabase(connection({ profileId: "p1" }), "crm");
  expect(recallDatabases(connection({}))).toEqual(["shop"]);
  expect(recallDatabases(connection({ profileId: "p1", server: "moved:5432" }))).toEqual(["crm"]);
  for (const other of [{ username: "bob" }, { server: "db:5433" }, { system: "mysql" as const }]) {
    expect(recallDatabases(connection(other))).toEqual([]);
  }
});

test("forgets only the named databases of that place", () => {
  for (const name of ["shop", "crm", "Shop"]) rememberDatabase(connection({}), name);
  rememberDatabase(connection({ profileId: "p1" }), "shop");
  forgetDatabases(connection({}), ["shop", "other"]);
  expect(recallDatabases(connection({}))).toEqual(["Shop", "crm"]);
  expect(recallDatabases(connection({ profileId: "p1" }))).toEqual(["shop"]);
});

test.each(["{", "null", "[]", '{"p1":"shop"}', '{"p1":[1,null]}'])("ignores broken stored text %s", (text) => {
  localStorage.setItem("recentDatabases", text);
  expect(recallDatabases(connection({ profileId: "p1" }))).toEqual([]);
  rememberDatabase(connection({ profileId: "p1" }), "shop");
  expect(recallDatabases(connection({ profileId: "p1" }))).toEqual(["shop"]);
});
