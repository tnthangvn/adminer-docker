import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import type { QueryRequest, StatementResult } from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";
import { writeDraft } from "@/client/sql/saved-sql";

const ROOT = "/api/connections/k1";
const QUERY = `${ROOT}/databases/shop/query`;
const SCOPE = "db.local:5432/shop";
type Answer = [status: number, body: unknown];
type Reply = (body: unknown, signal?: AbortSignal | null) => Answer | Promise<Answer>;

let calls: { path: string; body: unknown }[];
let replies: Record<string, Reply>;
let runsSql: boolean;
const user = userEvent.setup();
const sent = (path: string) => calls.filter((call) => call.path === path).map(({ body }) => body);

vi.stubGlobal("fetch", async (url: string, { method = "GET", body, signal }: RequestInit) => {
  const path = decodeURIComponent(url);
  const parsed: unknown = body ? JSON.parse(String(body)) : undefined;
  calls.push({ path, body: parsed });
  const reply = replies[`${method} ${path}`];
  if (!reply) throw new TypeError(`No reply for ${method} ${path}`);
  const [status, answer] = await reply(parsed, signal);
  return new Response(status === 204 ? null : JSON.stringify(answer), { status });
});

const result = (sql: string, values: Partial<StatementResult> = {}): StatementResult => ({
  sql,
  elapsedMs: 4,
  error: null,
  columns: null,
  rows: null,
  affected: null,
  notices: [],
  truncated: false,
  ...values,
});
const answer =
  (results: StatementResult[], openTransaction = false): Reply =>
  () => [200, { results, openTransaction }];

beforeEach(async () => {
  localStorage.clear();
  await changeLocale("en");
  Range.prototype.getClientRects = () => [] as unknown as DOMRectList;
  calls = [];
  runsSql = true;
  replies = {
    [`GET ${ROOT}`]: () => [
      200,
      {
        id: "k1",
        system: "postgresql",
        server: "db.local:5432",
        username: "ann",
        capabilities: { sql: runsSql, keys: false },
      },
    ],
    [`GET ${ROOT}/databases/shop/schemas/public/tables`]: () => [200, []],
    [`GET ${ROOT}/databases/shop/schemas/public/graph`]: () => [200, { tables: [], foreignKeys: [] }],
  };
});

async function open(draft: string) {
  writeDraft(SCOPE, draft);
  history.replaceState(null, "", "/c/k1/shop/public/sql");
  const view = render(<App />);
  await screen.findByRole("textbox", { name: "SQL to run" });
  return view;
}
const runAll = async () => user.click(await screen.findByRole("button", { name: "Run all" }));
const run = () => user.click(screen.getByRole("button", { name: /^Run/ }));

test("shows every statement of a run and underlines the error", async () => {
  const sql = "select id, id from box;\nselect * frm box;";
  const cells = [
    { text: "1", truncated: false },
    { text: "x".repeat(300), truncated: false },
  ];
  replies[`POST ${QUERY}`] = answer([
    result("select id, id from box", {
      columns: ["id", "id"].map((name) => ({ name, type: "text", kind: "text" })),
      rows: [cells],
      truncated: true,
      notices: ["NOTICE: hello"],
    }),
    result("select * frm box", { error: { message: 'syntax error at or near "frm"', position: 10, hint: "Look" } }),
  ]);
  const { container } = await open(sql);
  await runAll();

  const [first, second] = [await screen.findByRole("region", { name: "Result 1" }), screen.getByLabelText("Result 2")];
  expect(sent(QUERY)).toEqual([
    {
      queryId: expect.stringMatching(/^[0-9a-f]{32}$/),
      schema: "public",
      sql,
      rowLimit: 1000,
      stopOnError: true,
      transaction: false,
    } satisfies QueryRequest,
  ]);
  expect(screen.getByText("Ran 2 statements").textContent).toBe("Ran 2 statements, 1 failed");
  expect(within(first).getByText("First 1 row, there are more")).toBeTruthy();
  expect(within(first).getByText("NOTICE: hello")).toBeTruthy();
  expect(within(first).getByRole("columnheader", { name: /^id \(2\)/ })).toBeTruthy();
  expect(within(second).getByRole("alert").textContent).toBe('syntax error at or near "frm"Look');
  await waitFor(() => expect(container.querySelector(".cm-lintRange-error")?.textContent).toBe("frm"));

  expect(within(first).queryByText("x".repeat(300))).toBeNull();
  await user.click(within(first).getByRole("button", { name: "Open row 1" }));
  expect(within(screen.getByRole("complementary", { name: "Row 1" })).getByText("x".repeat(300))).toBeTruthy();
});

test("copies a result as CSV", async () => {
  replies[`POST ${QUERY}`] = answer([
    result("select 1", {
      columns: [{ name: "n", type: "integer", kind: "number" }],
      rows: [[{ text: "1", truncated: true }], [null]],
    }),
  ]);
  await open("select 1");
  await run();
  await user.click(await screen.findByRole("button", { name: "Copy or download" }));
  await user.click(screen.getByRole("menuitem", { name: "Copy as CSV" }));
  expect(await screen.findByText("Copied 2 rows. Very long values were cut.")).toBeTruthy();
  expect(await navigator.clipboard.readText()).toBe("n\n1\n");
});

test("warns that a transaction without COMMIT was undone", async () => {
  replies[`POST ${QUERY}`] = answer([result("begin"), result("delete from box", { affected: 3 })], true);
  await open("begin; delete from box");
  await runAll();
  expect(
    await screen.findByText("The transaction was never committed, so all of its changes were undone."),
  ).toBeTruthy();
  expect(screen.getByText("3 rows changed")).toBeTruthy();
});

test("says nothing was changed when a statement fails in one transaction", async () => {
  replies[`POST ${QUERY}`] = answer([result("drop table x", { error: { message: "no table" } })]);
  await open("drop table x");
  await user.click(screen.getByRole("checkbox", { name: "In one transaction" }));
  await run();
  expect(await screen.findByText(/^Nothing was changed/)).toBeTruthy();
});

test("cancels a run in the database", async () => {
  let finish: (answer: Answer) => void = () => {};
  replies[`POST ${QUERY}`] = () => new Promise<Answer>((resolve) => (finish = resolve));
  await open("update box set a = 1; select pg_sleep(60)");
  await runAll();
  const { queryId } = sent(QUERY)[0] as QueryRequest;
  replies[`POST ${QUERY}/${queryId}/cancel`] = () => {
    finish([409, { error: { code: "QUERY.CANCELLED", message: null } }]);
    return [204, null];
  };
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(
    await screen.findByText("The statement was cancelled. Statements that had already finished keep their changes."),
  ).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
});

test("explains one statement, and can stop doing so", async () => {
  replies[`POST ${QUERY}/explain`] = () => [200, { plan: "Seq Scan on box\n  Filter: x" }];
  await open("select 1");
  await user.click(screen.getByRole("button", { name: "Explain" }));
  expect(await screen.findByText(/Seq Scan on box/)).toBeTruthy();
  expect(sent(`${QUERY}/explain`)).toEqual([{ schema: "public", sql: "select 1", analyze: false }]);

  replies[`POST ${QUERY}/explain`] = (_, signal) =>
    new Promise((_resolve, reject) =>
      signal?.addEventListener("abort", () => reject(new DOMException("", "AbortError"))),
    );
  await user.click(screen.getByRole("button", { name: "Explain analyze" }));
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  expect(await screen.findByText("The statement was cancelled.")).toBeTruthy();
});

test("refuses to explain several statements at once", async () => {
  await open("select 1; select 2");
  const editor = screen.getByRole("textbox", { name: "SQL to run" });
  fireEvent.keyDown(editor, { key: "a", ctrlKey: true });
  await user.click(await screen.findByRole("button", { name: "Explain" }));
  expect(await screen.findByText(/^Explain works on one statement/)).toBeTruthy();
  expect(sent(`${QUERY}/explain`)).toEqual([]);
});

test("keeps the text typed and shows why a run failed", async () => {
  replies[`POST ${QUERY}`] = () => [502, { error: { code: "CONNECTION.LOST", message: "server closed" } }];
  await open("select 1");
  await run();
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("The connection to the database was lost.");
  expect(alert.textContent).toContain("server closed");
  expect(screen.getByRole("textbox", { name: "SQL to run" }).textContent).toBe("select 1");
});

test("offers SQL, Import and Export only where SQL can run", async () => {
  const { unmount } = await open("");
  const menu = () => within(screen.getByRole("navigation", { name: "Database" }));
  expect(menu().getByRole("link", { name: "SQL" }).getAttribute("aria-current")).toBe("page");
  expect(menu().getByRole("link", { name: "Import" }).getAttribute("href")).toBe("/c/k1/shop/public/import");
  expect(menu().getByRole("link", { name: "Export" })).toBeTruthy();
  unmount();
  runsSql = false;
  await open("");
  expect(menu().queryByRole("link", { name: "SQL" })).toBeNull();
});
