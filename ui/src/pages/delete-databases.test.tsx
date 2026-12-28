import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import type { DatabaseDeletion, DatabaseError } from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";

const BASE = "/api/connections/k1";
const DELETE = `${BASE}/databases/delete`;
const width = window.innerWidth;

let names: string[];
let canDrop: boolean;
let failures: Record<string, DatabaseError>;
let answer: () => Promise<void>;
let sent: DatabaseDeletion[];
let requests: string[];

const json = (value: unknown, status = 200) => new Response(JSON.stringify(value), { status });

async function deleteDatabases(body: string) {
  const request: DatabaseDeletion = JSON.parse(body);
  sent.push(request);
  await answer();
  const results = request.databases.map((database) => {
    const failure = failures[database];
    const error = failure?.code === "DATABASE.IN_USE" && request.closeConnections ? null : (failure ?? null);
    if (!error) names = names.filter((name) => name !== database);
    return { database, error };
  });
  return json({ results });
}

vi.stubGlobal("fetch", async (url: string, options?: RequestInit) => {
  requests.push(url);
  const capabilities = { sql: true, schemas: true, structure: true, alter: true, keys: false, regex: true };
  if (url === BASE) {
    return json({
      id: "k1",
      system: "postgresql",
      server: "db",
      username: "ann",
      capabilities: { ...capabilities, dropDatabases: canDrop },
    });
  }
  if (url === DELETE) return deleteDatabases(String(options?.body));
  if (url === `${BASE}/databases`) return json(names.map((name) => ({ name, isProtected: name === "postgres" })));
  if (url === `${BASE}/database-sizes`) return json(names.map((name) => ({ name, sizeBytes: 1024 })));
  if (url.startsWith(`${BASE}/databases/gone/`)) return json({ error: { code: "CONNECTION.DATABASE_NOT_FOUND" } }, 422);
  if (url.endsWith("/schemas")) return json([{ name: "public", tableCount: 0, isDefault: true }]);
  if (url.endsWith("/tables")) return json([]);
  if (url.endsWith("/graph")) return json({ tables: [], foreignKeys: [] });
  throw new TypeError(`No reply for ${url}`);
});

beforeEach(async () => {
  localStorage.clear();
  await changeLocale("en");
  window.innerWidth = 1440;
  names = ["crm", "postgres", "shop", "shop_old"];
  canDrop = true;
  failures = {};
  answer = async () => {};
  sent = [];
  requests = [];
});

afterEach(() => {
  window.innerWidth = width;
});

function open(url = "/c/k1") {
  history.replaceState(null, "", url);
  return render(<App />);
}

const box = (name: string) => screen.findByRole<HTMLInputElement>("checkbox", { name });
const pick = async (...picked: string[]) => {
  for (const name of picked) await userEvent.click(await box(`Select ${name}`));
};
const ask = (label: string) => userEvent.click(screen.getByRole("button", { name: label }));
const dialog = () => within(screen.getByRole("alertdialog"));
const confirmButton = (label: string) => dialog().getByRole<HTMLButtonElement>("button", { name: label });
const rowNames = () =>
  within(screen.getByRole("table", { name: "Databases" }))
    .getAllByRole("link")
    .map((link) => link.textContent);

test("deletes one database only after its name was typed", async () => {
  open();
  await pick("shop");
  expect(location.pathname).toBe("/c/k1");
  expect(screen.getByText("1 selected")).toBeTruthy();
  await ask("Delete database…");

  expect(dialog().getByRole("heading").textContent).toBe("Delete shop?");
  expect(dialog().getByText(/cannot be undone/)).toBeTruthy();
  expect(dialog().getByRole("listitem").textContent).toBe("shop1 kB");
  expect(dialog().queryByRole("checkbox")).toBeNull();
  const field = dialog().getByRole("textbox", { name: "Type the database name shop to confirm" });
  expect(document.activeElement).toBe(field);
  for (const wrong of ["sho", "Shop", "shop ", "1"]) {
    await userEvent.clear(field);
    await userEvent.type(field, `${wrong}{Enter}`);
    expect(confirmButton("Delete database").disabled).toBe(true);
  }
  expect(sent).toEqual([]);

  await userEvent.clear(field);
  await userEvent.type(field, "shop");
  expect(sent).toEqual([]);
  await userEvent.click(confirmButton("Delete database"));

  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(sent).toEqual([{ databases: ["shop"], closeConnections: false }]);
  expect(screen.getByRole("status").textContent).toBe("Deleted 1 database");
  await waitFor(() => expect(rowNames()).toEqual(["crm", "postgres", "shop_old"]));
  expect(requests.filter((url) => url === `${BASE}/database-sizes`)).toHaveLength(2);
});

test("asks for the name of one database and the number of several in Vietnamese too", async () => {
  await changeLocale("vi");
  open();
  await userEvent.click(await box("Chọn shop"));
  await ask("Xoá database…");
  expect(dialog().getByRole("heading").textContent).toBe("Xoá shop?");
  expect(dialog().getByRole("textbox", { name: "Gõ tên database shop để xác nhận" })).toBeTruthy();
  await userEvent.click(confirmButton("Huỷ"));
  await userEvent.click(await box("Chọn crm"));
  await ask("Xoá database…");
  expect(dialog().getByRole("textbox", { name: "Gõ số database, 2, để xác nhận" })).toBeTruthy();
});

test("selects everything shown except what the server needs", async () => {
  open();
  expect((await box("Select postgres")).disabled).toBe(true);
  await userEvent.type(screen.getByRole("searchbox", { name: "Filter by database name" }), "s");
  await userEvent.click(await box("Select all databases shown"));
  await userEvent.clear(screen.getByRole("searchbox", { name: "Filter by database name" }));
  expect((await box("Select crm")).checked).toBe(false);
  expect((await box("Select all databases shown")).indeterminate).toBe(true);

  await ask("Delete databases…");
  expect(
    dialog()
      .getAllByRole("listitem")
      .map((item) => item.textContent),
  ).toEqual(["shop1 kB", "shop_old1 kB"]);
  await userEvent.keyboard("3");
  expect(confirmButton("Delete 2 databases").disabled).toBe(true);
  await userEvent.keyboard("{Backspace}2{Enter}");
  await waitFor(() => expect(sent).toEqual([{ databases: ["shop", "shop_old"], closeConnections: false }]));
});

test("sends nothing when it is cancelled, and nothing twice", async () => {
  open();
  await pick("shop");
  await ask("Delete database…");
  await userEvent.keyboard("shop");
  await userEvent.click(confirmButton("Cancel"));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(sent).toEqual([]);

  let finish = () => {};
  answer = () => new Promise((resolve) => (finish = resolve));
  await ask("Delete database…");
  expect(dialog().getByRole<HTMLInputElement>("textbox").value).toBe("");
  await userEvent.keyboard("shop{Enter}{Enter}{Escape}");
  expect(screen.getByRole("alertdialog")).toBeTruthy();
  finish();
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(sent).toHaveLength(1);
});

test("keeps the databases that were not deleted and says why", async () => {
  failures = {
    crm: { code: "QUERY.FAILED", message: "must be owner of database crm" },
    shop_old: { code: "CONNECTION.DATABASE_NOT_FOUND" },
  };
  open();
  await pick("crm", "shop", "shop_old");
  await ask("Delete databases…");
  await userEvent.keyboard("3{Enter}");

  const alert = await dialog().findByRole("alert");
  expect(alert.textContent).toContain("Not deleted: crm.");
  expect(alert.textContent).toContain("must be owner of database crm");
  expect(alert.textContent).toContain("Not deleted: shop_old. This database does not exist.");
  expect(dialog().getByText("Deleted: shop.")).toBeTruthy();
  expect(dialog().getByRole<HTMLInputElement>("textbox").value).toBe("");
  expect(confirmButton("Delete 2 databases").disabled).toBe(true);
  await userEvent.click(confirmButton("Cancel"));
  expect(screen.getByText("2 selected")).toBeTruthy();
  expect(screen.getByRole("status").textContent).toBe("Deleted 1 database");
});

test("closes the connections of others only when that is ticked", async () => {
  failures = { shop: { code: "DATABASE.IN_USE", message: "other sessions", connections: 1234 } };
  open();
  await pick("shop");
  await ask("Delete database…");
  await userEvent.keyboard("shop{Enter}");

  expect(await dialog().findByText("1,234 connections use shop.")).toBeTruthy();
  const close = dialog().getByRole<HTMLInputElement>("checkbox", { name: /^Close the connections that use it/ });
  expect(close.checked).toBe(false);
  await userEvent.click(confirmButton("Delete database"));
  await waitFor(() => expect(sent).toHaveLength(2));
  expect(sent[1]).toEqual({ databases: ["shop"], closeConnections: false });

  await waitFor(() => expect(confirmButton("Delete database").disabled).toBe(false));
  await userEvent.click(dialog().getByRole("checkbox"));
  await userEvent.click(confirmButton("Delete database"));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(sent[2]).toEqual({ databases: ["shop"], closeConnections: true });
});

test("forgets the recent entry and the cached pages of a deleted database", async () => {
  open("/c/k1/shop");
  await screen.findByText("This schema has no tables");
  await userEvent.click(screen.getByRole("link", { name: "Databases" }));
  const recent = await screen.findByRole("region", { name: "Recent" });
  expect(within(recent).getByRole("link", { name: "shop" })).toBeTruthy();
  await pick("shop");
  await ask("Delete database…");
  await userEvent.keyboard("shop{Enter}");
  await waitFor(() => expect(screen.queryByRole("region", { name: "Recent" })).toBeNull());
  expect(localStorage.getItem("recentDatabases")).not.toContain("shop");

  const before = requests.length;
  history.back();
  await waitFor(() => expect(requests.slice(before)).toContain(`${BASE}/databases/shop/schemas/public/tables`));
});

test("a link to a deleted database leads back to the list", async () => {
  open("/c/k1/gone/public");
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("This database does not exist.");
  await userEvent.click(within(alert).getByRole("link", { name: "All databases" }));
  await screen.findByRole("link", { name: "crm" });
  expect(location.pathname).toBe("/c/k1");
});

test("offers nothing to select where databases cannot be deleted", async () => {
  canDrop = false;
  open();
  await screen.findByRole("link", { name: "crm" });
  expect(screen.queryByRole("checkbox")).toBeNull();
});
