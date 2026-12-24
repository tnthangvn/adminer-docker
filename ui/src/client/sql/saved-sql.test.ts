import { beforeEach, describe, expect, it } from "vitest";
import { addToHistory, clearHistory, holdsPassword, readDraft, readHistory, writeDraft } from "@/client/sql/saved-sql";

beforeEach(() => localStorage.clear());

describe("history", () => {
  it("keeps the newest first, once each, separately for each database", () => {
    addToHistory("a", "select 1", 1);
    addToHistory("a", "select 2", 2);
    addToHistory("a", "select 1", 3);
    addToHistory("b", "select 9", 4);
    expect(readHistory("a")).toEqual([
      { sql: "select 1", ranAt: 3 },
      { sql: "select 2", ranAt: 2 },
    ]);
    clearHistory("a");
    expect(readHistory("a")).toEqual([]);
    expect(readHistory("b")).toHaveLength(1);
  });

  it("stops at 200 statements and leaves out blank and very long ones", () => {
    for (let i = 0; i < 205; i += 1) addToHistory("a", `select ${i}`, i);
    addToHistory("a", "  \n", 300);
    addToHistory("a", `select '${"é".repeat(50_001)}'`, 301);
    expect(readHistory("a")).toHaveLength(200);
    expect(readHistory("a")[0]?.sql).toBe("select 204");
  });

  it("drops the oldest statements before the browser runs out of room", () => {
    for (let i = 0; i < 20; i += 1) addToHistory("a", `select ${i}, '${"x".repeat(90_000)}'`, i);
    expect(readHistory("a").length).toBeLessThan(12);
    expect(readHistory("a")[0]?.sql).toMatch(/^select 19,/);
  });

  it("ignores stored text it cannot read", () => {
    localStorage.setItem("sqlHistory:a", "{broken");
    expect(readHistory("a")).toEqual([]);
    localStorage.setItem("sqlHistory:a", '[null, {"sql": 1}, {"sql": "select 1", "ranAt": 5}]');
    expect(readHistory("a")).toEqual([{ sql: "select 1", ranAt: 5 }]);
  });
});

describe("passwords", () => {
  it.each([
    "alter user keeper password 'x1'",
    "create role keeper with encrypted password $$x1$$",
    "create subscription s connection 'host=h user=u password=x1' publication p",
    "select dblink('postgres://keeper:x1@host/db')",
    "create user mapping for u server s options (user 'k', password 'x1')",
    "create user keeper identified by 'x1'",
    'alter user keeper identified by "x1"',
    "create user keeper identified with caching_sha2_password by 'x1'",
    "create user keeper identified via mysql_native_password using password('x1')",
    'set password for keeper = "x1"',
    "change replication source to source_password='x1'",
  ])("never stores: %s", (sql) => {
    expect(holdsPassword(sql)).toBe(true);
    addToHistory("a", sql, 1);
    writeDraft("a", sql);
    expect(JSON.stringify(localStorage)).not.toContain("x1");
  });

  it("still stores a query that only mentions a password column", () => {
    expect(holdsPassword("select id, password_hash, password from keeper")).toBe(false);
  });
});

it("keeps the draft exactly as typed", () => {
  writeDraft("a", "  select 1;\n");
  expect(readDraft("a")).toBe("  select 1;\n");
  expect(readDraft("b")).toBe("");
});
