import { expect, test } from "vitest";
import { databasePath, schemaPagePath, schemaPath, serverSqlPath, tablePath, tablesPath } from "@/client/paths";

test("a table called schema does not open the diagram", () => {
  const address = { connectionId: "k1", database: "shop", schema: "public", table: "schema" };
  expect(tablePath(address)).toBe("/c/k1/shop/public/schema/data");
  expect(tablePath({ ...address, table: "crate" })).toBe("/c/k1/shop/public/crate");
  expect(schemaPath("k1", "shop", "public")).toBe("/c/k1/shop/public/schema");
});

test("a table called like a menu item opens as a table", () => {
  const address = { connectionId: "k1", database: "shop", schema: "public" };
  for (const table of ["sql", "import", "export"] as const) {
    expect(tablePath({ ...address, table })).toBe(`${schemaPagePath(address, table)}/data`);
  }
});

test("encodes names so a reload never looks like a file or another path", () => {
  expect(tablesPath("k1", "a/b c%", "v1.2")).toBe("/c/k1/a%2Fb%20c%25/v1%2E2");
});

test("the SQL page of the server has an address no database can take", () => {
  expect(serverSqlPath("k1")).toBe("/sql/k1");
  expect(serverSqlPath("k1", "a&b/c d")).toBe("/sql/k1?database=a%26b%2Fc%20d");
  expect(databasePath("k1", "sql")).toBe("/c/k1/sql");
});
