import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import type { QueryRequest } from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";
import { readDraft, writeDraft } from "@/client/sql/saved-sql";
import { optionsOf, pickOption } from "@/test-select";

const ROOT = "/api/connections/k1";
const SCOPE = "db.local:5432/";
const user = userEvent.setup();
let system: string;
let runsSql: boolean;
let names: string[];
let calls: { path: string; body: unknown }[];
let finish: ((response: Response) => void) | undefined;
let isSlow: boolean;

const json = (value: unknown, status = 200) => new Response(JSON.stringify(value), { status });

vi.stubGlobal("fetch", async (url: string, { method = "GET", body }: RequestInit) => {
  const path = decodeURIComponent(url).slice(ROOT.length);
  const request = body ? JSON.parse(String(body)) : undefined;
  if (method === "POST") calls.push({ path, body: request });
  const schemas = system === "postgresql";
  const capabilities = { sql: true, schemas, keys: false, serverSql: runsSql, createDatabases: runsSql };
  if (path === "") return json({ id: "k1", system, server: "db.local:5432", username: "ann", capabilities });
  if (path === "/query/place") return json({ database: schemas ? "postgres" : null });
  if (path === "/databases") return json(names.map((name) => ({ name, isProtected: false })));
  if (path === "/database-sizes") return json([]);
  if (path.endsWith("/schemas")) return json([{ name: schemas ? "public" : "-", tableCount: 0, isDefault: true }]);
  if (path.endsWith("/tables")) return json([]);
  if (path.endsWith("/graph")) return json({ tables: [], foreignKeys: [] });
  if (path.endsWith("/explain")) return json({ plan: "Result" });
  if (path.endsWith("/cancel")) {
    finish?.(json({ error: { code: "QUERY.CANCELLED" } }, 409));
    return new Response(null, { status: 204 });
  }
  if (path.endsWith("/query")) {
    if (isSlow) return new Promise<Response>((resolve) => (finish = resolve));
    const { sql } = request as QueryRequest;
    const added = /create database (\w+)/.exec(sql)?.[1];
    if (added) names = [...names, added];
    const nothing = { error: null, columns: null, rows: null, affected: null, notices: [], truncated: false };
    return json({ results: [{ sql, elapsedMs: 1, ...nothing }], openTransaction: false });
  }
  throw new TypeError(`No reply for ${method} ${path}`);
});

beforeEach(async () => {
  localStorage.clear();
  await changeLocale("en");
  Range.prototype.getClientRects = () => [] as unknown as DOMRectList;
  system = "postgresql";
  runsSql = true;
  names = ["postgres", "shop", "sql"];
  calls = [];
  isSlow = false;
  finish = undefined;
});

async function open(draft: string, url = "/sql/k1") {
  writeDraft(SCOPE, draft);
  history.replaceState(null, "", url);
  render(<App />);
  await screen.findByRole("textbox", { name: "SQL to run" });
}
const run = async () => user.click(await screen.findByRole("button", { name: /^Run( |Ctrl|⌘|$)/ }));
const field = () => screen.getByRole("combobox", { name: "Database" });

test("says which PostgreSQL database it runs on, and runs there", async () => {
  await open("select 1");
  expect(await screen.findByText("Running on: postgres")).toBeTruthy();
  expect(field().textContent).toBe("Default: postgres");
  await run();
  await screen.findByRole("region", { name: /Result/ });
  expect(calls).toEqual([
    { path: "/databases/postgres/query", body: expect.objectContaining({ sql: "select 1", transaction: false }) },
  ]);
  expect((calls[0]!.body as QueryRequest).schema).toBeUndefined();
});

test("choosing a database keeps the text, also one that is not saved, and clears the old result", async () => {
  const secret = "alter role ann password 'x'";
  await open("");
  await user.click(screen.getByRole("textbox", { name: "SQL to run" }));
  await user.paste(secret);
  expect(readDraft(SCOPE)).toBe("");
  await run();
  await screen.findByRole("region", { name: /Result/ });
  expect(await optionsOf(field())).toEqual(["Default: postgres", "postgres", "shop", "sql"]);
  await pickOption(field(), "sql");
  expect(await screen.findByText("Running on: sql")).toBeTruthy();
  expect(location.pathname + location.search).toBe("/sql/k1?database=sql");
  expect(screen.getByRole("textbox", { name: "SQL to run" }).textContent).toBe(secret);
  await waitFor(() => expect(screen.queryByRole("region", { name: /Result/ })).toBeNull());
  await run();
  await waitFor(() => expect(calls.at(-1)?.path).toBe("/databases/sql/query"));
});

test("runs MySQL without any database, explains and cancels there", async () => {
  system = "mysql";
  await open("show databases");
  expect(field().textContent).toBe("No database");
  expect(screen.getByText(/USE only lasts for one run/)).toBeTruthy();
  expect(screen.queryByText(/Running on/)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Explain" }));
  expect(await screen.findByText("Result")).toBeTruthy();
  isSlow = true;
  await run();
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  expect(await screen.findByText("The statement was cancelled.")).toBeTruthy();
  const { queryId } = calls[1]!.body as QueryRequest;
  expect(calls.map(({ path }) => path)).toEqual(["/query/explain", "/query", `/query/${queryId}/cancel`]);
});

test("the header says that no database is chosen and leads back to a fresh list", async () => {
  await open("create database fresh");
  const nav = within(screen.getByRole("navigation"));
  expect(nav.getByRole("link", { name: "SQL" }).getAttribute("aria-current")).toBe("page");
  expect(nav.getByRole("link", { name: "Databases" }).getAttribute("aria-current")).toBeNull();
  const menu = screen.getByRole("button", { name: "Open a database, none is chosen now" });
  expect(menu.textContent).toBe("No database chosen");
  await run();
  await screen.findByRole("region", { name: /Result/ });
  await user.click(menu);
  expect(await screen.findByRole("option", { name: "fresh" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "All databases" }));
  await waitFor(() => expect(location.pathname).toBe("/c/k1"));
  expect(await screen.findByRole("link", { name: "fresh" })).toBeTruthy();
});

test("a system without SQL for the whole server goes to the list", async () => {
  runsSql = false;
  system = "sqlite";
  history.replaceState(null, "", "/sql/k1");
  render(<App />);
  await waitFor(() => expect(location.pathname).toBe("/c/k1"));
});
