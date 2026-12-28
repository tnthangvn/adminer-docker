import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import { changeLocale } from "@/client/i18n";

const BASE = "/api/connections/k1";
const NAMES = ["crm", "shop", "shop-dev"];
let system: string;
let failing: boolean;

const json = (value: unknown, status = 200) => new Response(JSON.stringify(value), { status });

vi.stubGlobal("fetch", async (url: string) => {
  const isRedis = system === "redis";
  if (url === BASE) {
    const capabilities = { sql: !isRedis, schemas: !isRedis, keys: isRedis };
    return json({ id: "k1", system, server: "db", username: "ann", capabilities });
  }
  if (url === `${BASE}/databases`) {
    return failing
      ? json({ error: { code: "CONNECTION.LOST", message: "terminated" } }, 502)
      : json(NAMES.map((name) => ({ name })));
  }
  if (url === `${BASE}/database-sizes`) return json([]);
  if (url === `${BASE}/redis`) return json({ databases: [0, 1].map((index) => ({ index, keys: 0 })) });
  if (url.endsWith("/schemas")) {
    return json(["archive", "public"].map((name) => ({ name, tableCount: 0, isDefault: name === "public" })));
  }
  if (url.endsWith("/tables")) return json([]);
  if (url.endsWith("/graph")) return json({ tables: [], foreignKeys: [] });
  if (url.includes("/keys")) return json({ keys: [], cursor: null });
  throw new TypeError(`No reply for ${url}`);
});

beforeEach(async () => {
  localStorage.clear();
  await changeLocale("en");
  system = "postgresql";
  failing = false;
});

function open(url: string) {
  history.replaceState(null, "", url);
  render(<App />);
}

const openMenu = async (name: string) =>
  userEvent.click(await screen.findByRole("button", { name: `Change database, now ${name}` }));

const choices = () =>
  within(screen.getByRole("dialog"))
    .queryAllByRole("option")
    .map((item) => item.textContent);

test("finds a database from the header with the keyboard", async () => {
  open("/c/k1/shop/public");
  await openMenu("shop");
  const search = await screen.findByRole("searchbox", { name: "Filter by database name" });
  expect(document.activeElement).toBe(search);
  expect(choices()).toEqual(NAMES);
  expect(screen.getByRole("option", { selected: true }).textContent).toBe("shop");
  await userEvent.keyboard("zzz");
  expect(choices()).toEqual([]);
  expect(screen.getByText("No database matches this filter")).toBeTruthy();
  expect(screen.getByRole("button", { name: "All databases" })).toBeTruthy();
  await userEvent.clear(search);
  await userEvent.keyboard("dev{Enter}");
  await waitFor(() => expect(location.pathname).toBe("/c/k1/shop-dev/public"));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("moves with the arrows from the current database, and Escape goes back to the button", async () => {
  open("/c/k1/shop/public");
  await openMenu("shop");
  await screen.findByRole("searchbox", { name: "Filter by database name" });
  await userEvent.keyboard("{ArrowDown}");
  expect(document.activeElement?.textContent).toBe("shop");
  await userEvent.keyboard("{ArrowDown}");
  expect(document.activeElement?.textContent).toBe("shop-dev");
  await userEvent.keyboard("{ArrowUp}{ArrowUp}{ArrowUp}{ArrowUp}");
  expect(document.activeElement?.textContent).toBe("All databases");
  await userEvent.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement?.getAttribute("aria-label")).toBe("Change database, now shop");
});

test("goes back to every database from the menu, also when the list cannot be loaded", async () => {
  failing = true;
  open("/c/k1/shop/public");
  await openMenu("shop");
  const menu = await screen.findByRole("dialog");
  expect((await within(menu).findByRole("alert")).textContent).toContain("connection to the database was lost");
  failing = false;
  await userEvent.click(within(menu).getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(choices()).toEqual(NAMES));
  await userEvent.click(within(menu).getByRole("button", { name: "All databases" }));
  await waitFor(() => expect(location.pathname).toBe("/c/k1"));
});

test("the schema menu has a search and no way to every database", async () => {
  open("/c/k1/shop/public");
  await userEvent.click(await screen.findByRole("button", { name: "Change schema, now public" }));
  await screen.findByRole("searchbox", { name: "Filter by schema name" });
  expect(screen.queryByRole("button", { name: "All databases" })).toBeNull();
  await userEvent.keyboard("arc{Enter}");
  await waitFor(() => expect(location.pathname).toBe("/c/k1/shop/archive"));
});

test("the first tab leads to every database and is the current one there", async () => {
  open("/c/k1/shop/public");
  const nav = screen.getByRole("navigation");
  const tab = await within(nav).findByRole("link", { name: "Databases" });
  expect(within(nav).getAllByRole("link")[0]).toBe(tab);
  expect(tab.getAttribute("aria-current")).toBeNull();
  await userEvent.click(tab);
  await waitFor(() => expect(location.pathname).toBe("/c/k1"));
  const links = within(screen.getByRole("navigation")).getAllByRole("link");
  expect(links.map((link) => [link.textContent, link.getAttribute("aria-current")])).toEqual([["Databases", "page"]]);
});

test("Redis has the tab and the pinned entry too", async () => {
  system = "redis";
  open("/r/k1/0");
  const tab = await screen.findByRole("link", { name: "Databases" });
  expect(tab.getAttribute("href")).toBe("/r/k1");
  await openMenu("0");
  await userEvent.click(await screen.findByRole("button", { name: "All databases" }));
  await waitFor(() => expect(location.pathname).toBe("/r/k1"));
});

test("a SQLite file has a single database, so no tab leads to a list", async () => {
  system = "sqlite";
  open("/c/k1/main/-");
  await screen.findByRole("link", { name: "Tables" });
  await screen.findByRole("heading", { level: 1 });
  expect(screen.queryByRole("link", { name: "Databases" })).toBeNull();
  expect(screen.queryByRole("button", { name: /Change database/ })).toBeNull();
});
