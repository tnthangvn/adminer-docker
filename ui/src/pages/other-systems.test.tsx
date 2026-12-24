import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import { storeAccessToken } from "@/client/access-token";
import type { Connection, System } from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";
import { startPath } from "@/client/systems";

const ROOT = "/api/connections/k1";
const capabilities = { sql: true, schemas: false, structure: true, alter: true, keys: false, regex: true };
const SERVERS = {
  sqlite: { system: "sqlite", server: "/home/ann/boats.db", database: "main" },
  mysql: { system: "mysql", server: "db:3306", database: "shop" },
} satisfies Partial<Record<System, Partial<Connection>>>;

let open: (typeof SERVERS)[keyof typeof SERVERS];
let sent: unknown[];

vi.stubGlobal("fetch", async (url: string, { body }: RequestInit) => {
  const place = `${ROOT}/databases/${open.database}/schemas/-`;
  if (url === `${place}/tables/actions`) {
    const request = JSON.parse(String(body)) as { tables: string[] };
    sent.push(request);
    return Response.json({ results: request.tables.map((table) => ({ table })) });
  }
  const answers: Record<string, unknown> = {
    [ROOT]: { id: "k1", username: "ann", capabilities, ...open },
    [`${place}/tables`]: [{ name: "box", kind: "table" }],
    [`${place}/graph`]: { tables: [], foreignKeys: [] },
  };
  return Response.json(answers[url] ?? {});
});

async function visit(system: keyof typeof SERVERS, page = "") {
  open = SERVERS[system];
  history.replaceState(null, "", `/c/k1/${open.database}/-${page}`);
  render(<App />);
  await screen.findByRole("heading", { level: 1 });
}

beforeEach(async () => {
  localStorage.clear();
  sessionStorage.clear();
  storeAccessToken("token");
  await changeLocale("en");
  sent = [];
});

test("SQLite opens its only database at once", () => {
  expect(startPath({ id: "k1", system: "sqlite", database: null } as Connection)).toBe("/c/k1/main");
  expect(startPath({ id: "k1", system: "mysql", database: null } as Connection)).toBe("/c/k1");
});

test("SQLite shows the file instead of a server, a database and a schema", async () => {
  await visit("sqlite");
  const location = screen.getByRole("group", { name: "Current location" });
  expect(await within(location).findByText("boats.db")).toBeTruthy();
  expect(location.textContent).toBe("boats.db");
  expect(within(location).queryByRole("button")).toBeNull();
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("boats.db");
});

test("SQLite vacuums the whole file and cannot cascade", async () => {
  await visit("sqlite");
  await userEvent.click(await screen.findByRole("checkbox", { name: "Select box" }));
  await userEvent.click(screen.getByRole("button", { name: "Vacuum file" }));
  expect(await screen.findByText("Vacuumed the whole file")).toBeTruthy();
  expect(sent).toEqual([{ action: "vacuum", tables: ["box"], cascade: false }]);

  await userEvent.click(screen.getByRole("checkbox", { name: "Select box" }));
  await userEvent.click(screen.getByRole("button", { name: "Drop…" }));
  expect(within(screen.getByRole("alertdialog")).queryByRole("checkbox")).toBeNull();
});

test("MySQL shows one level, optimizes, and says what a cascade does there", async () => {
  await visit("mysql");
  expect(await screen.findByRole("button", { name: "Change database, now shop" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Change schema/ })).toBeNull();
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("shop");

  await userEvent.click(await screen.findByRole("checkbox", { name: "Select box" }));
  await userEvent.click(screen.getByRole("button", { name: "Optimize" }));
  expect(await screen.findByText("Optimized 1 table")).toBeTruthy();
  await userEvent.click(screen.getByRole("checkbox", { name: "Select box" }));
  await userEvent.click(screen.getByRole("button", { name: "Drop…" }));
  expect(screen.getByRole("checkbox", { name: /Also drop foreign keys that point to these/ })).toBeTruthy();
});

test.each([
  ["sqlite", "boats.db"],
  ["mysql", "shop"],
] as const)("export and import on %s are about the whole database", async (system, name) => {
  await visit(system, "/export");
  expect(await screen.findByRole("heading", { name: `Export ${name}` })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Whole database" })).toBeTruthy();
  expect(screen.queryByText(/schema/i, { selector: "main *" })).toBeNull();

  await userEvent.click(screen.getByRole("link", { name: "Import" }));
  expect(await screen.findByRole("heading", { name: `Import into ${name}` })).toBeTruthy();
});
