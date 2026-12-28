import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import { changeLocale } from "@/client/i18n";

const BASE = "/api/connections/k1";
const NAMES = ["\\", "crm", "port_dev", "port_test", "shop", "shop-dev", "shop/a b'\"c"];
const SIZES = [
  { name: "\\", sizeBytes: null },
  { name: "crm", sizeBytes: 1024 },
  { name: "port_dev", sizeBytes: 2048 },
  { name: "port_test", sizeBytes: 3 * 1024 ** 2 },
  { name: "shop", sizeBytes: 1024 ** 2 },
  { name: "shop-dev", sizeBytes: 0 },
];
const names = (list: string[]) => list.map((name) => ({ name }));

let system: string;
let databases: () => Response | Promise<Response>;
let sizes: () => Response | Promise<Response>;
let requests: string[];
const width = window.innerWidth;

const json = (value: unknown, status = 200) => new Response(JSON.stringify(value), { status });

vi.stubGlobal("fetch", async (url: string) => {
  requests.push(url);
  if (url === BASE) return json({ id: "k1", system, server: "db", username: "ann" });
  if (url === `${BASE}/databases`) return databases();
  if (url === `${BASE}/database-sizes`) return sizes();
  if (url.endsWith("/schemas")) return json([{ name: "public", tableCount: 0, isDefault: true }]);
  if (url.endsWith("/tables")) return json([]);
  if (url.endsWith("/graph")) return json({ tables: [], foreignKeys: [] });
  throw new TypeError(`No reply for ${url}`);
});

beforeEach(async () => {
  localStorage.clear();
  await changeLocale("en");
  window.innerWidth = 1440;
  system = "postgresql";
  databases = () => json(names(NAMES));
  sizes = () => json(SIZES);
  requests = [];
});

afterEach(() => {
  window.innerWidth = width;
});

function open(url = "/c/k1") {
  history.replaceState(null, "", url);
  return render(<App />);
}

const table = () => screen.getByRole("table", { name: "Databases" });
const rowNames = () =>
  within(table())
    .getAllByRole("link")
    .map((link) => link.textContent);
const search = () => screen.findByRole("searchbox", { name: "Filter by database name" });

test("lists the databases by name with their sizes, and sorts by size", async () => {
  open();
  expect(await screen.findByText("7 databases, 4.0 MB")).toBeTruthy();
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Databases");
  expect(rowNames()).toEqual(NAMES);
  const row = (name: string) => within(screen.getByRole("link", { name }).closest("tr")!);
  expect(row("port_test").getByText("3.0 MB")).toBeTruthy();
  expect(row("\\").getByText("Unknown")).toBeTruthy();

  await userEvent.click(screen.getByRole("button", { name: "Size" }));
  expect(rowNames().slice(0, 3)).toEqual(["port_test", "shop", "port_dev"]);
  expect(screen.getByRole("columnheader", { name: "Size" }).getAttribute("aria-sort")).toBe("descending");
});

test("links odd names to an address that opens them", async () => {
  open();
  const link = await screen.findByRole("link", { name: "\\" });
  expect(link.getAttribute("href")).toBe("/c/k1/%5C");
  await userEvent.click(link);
  await waitFor(() => expect(location.pathname).toBe("/c/k1/%5C/public"));
  await waitFor(() => expect(requests).toContain(`${BASE}/databases/%5C/schemas/public/tables`));
});

test("shows the names while the sizes are still on their way", async () => {
  let answer: (() => void) | undefined;
  sizes = () => new Promise((resolve) => (answer = () => resolve(json(SIZES))));
  open();
  expect(await screen.findByRole("link", { name: "crm" })).toBeTruthy();
  expect(screen.getByText("7 databases")).toBeTruthy();
  await waitFor(() => expect(requests).toContain(`${BASE}/database-sizes`));
  answer?.();
  expect(await screen.findByText("7 databases, 4.0 MB")).toBeTruthy();
});

test("works without sizes when they cannot be read", async () => {
  sizes = () => json({ error: { code: "QUERY.FAILED" } }, 422);
  open();
  await screen.findByRole("link", { name: "crm" });
  await waitFor(() => expect(screen.queryByRole("button", { name: "Size" })).toBeNull());
  expect(rowNames()).toEqual(NAMES);
  expect(screen.getByText("7 databases")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("does not ask for sizes of a SQLite file", async () => {
  system = "sqlite";
  databases = () => json(names(["main"]));
  open();
  await screen.findByRole("link", { name: "main" });
  await waitFor(() => expect(screen.queryByRole("button", { name: "Size" })).toBeNull());
  expect(requests).not.toContain(`${BASE}/database-sizes`);
});

test("the search has the focus on desktop, and Enter opens the first match", async () => {
  open();
  await screen.findByRole("link", { name: "crm" });
  expect(document.activeElement).toBe(await search());
  await userEvent.keyboard("{Enter}");
  expect(location.pathname).toBe("/c/k1");
  await userEvent.keyboard("SHOP");
  expect(rowNames()).toEqual(["shop", "shop-dev", "shop/a b'\"c"]);
  await userEvent.keyboard("{Enter}");
  await waitFor(() => expect(location.pathname).toBe("/c/k1/shop/public"));
});

test("the search does not open the keyboard of a phone", async () => {
  window.innerWidth = 360;
  open();
  await screen.findByRole("link", { name: "crm" });
  expect(document.activeElement).toBe(document.body);
});

test("a group shows only its databases, and clearing a search without results shows them all", async () => {
  open();
  const groups = await screen.findByRole("complementary", { name: "Groups" });
  const labels = within(groups)
    .getAllByRole("button")
    .map((button) => button.textContent);
  expect(labels).toEqual(["All databases 7", "port 2", "shop 2", "Other 3"]);
  await userEvent.click(within(groups).getByRole("button", { name: "port 2" }));
  expect(rowNames()).toEqual(["port_dev", "port_test"]);
  await userEvent.type(await search(), "shop");
  expect(screen.getByText("No database matches this filter")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Clear filter" }));
  expect(rowNames()).toEqual(NAMES);
});

test("has no groups when no two names start alike", async () => {
  databases = () => json(names(["crm", "shop"]));
  open();
  await screen.findByRole("link", { name: "crm" });
  expect(screen.queryByRole("complementary", { name: "Groups" })).toBeNull();
});

test("offers the databases opened last, without the ones that are gone", async () => {
  for (const name of ["gone", "crm", "shop"]) {
    const { unmount } = open(`/c/k1/${name}/public`);
    await screen.findByText("This schema has no tables");
    unmount();
  }
  open();
  const recent = await screen.findByRole("region", { name: "Recent" });
  const links = within(recent).getAllByRole("link");
  expect(links.map((link) => link.textContent)).toEqual(["shop", "crm"]);
  expect(links[0]!.getAttribute("href")).toBe("/c/k1/shop");
  await userEvent.type(await search(), "c");
  expect(screen.queryByRole("region", { name: "Recent" })).toBeNull();
});

test("has no list of recent databases before one was opened", async () => {
  open();
  await screen.findByRole("link", { name: "crm" });
  expect(screen.queryByRole("region", { name: "Recent" })).toBeNull();
});

test("says when there is nothing to open", async () => {
  databases = () => json([]);
  open();
  expect(await screen.findByText("There are no databases to open")).toBeTruthy();
});

test("shows why the names could not be loaded and tries again", async () => {
  databases = () => json({ error: { code: "CONNECTION.LOST", message: "terminated" } }, 502);
  open();
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("Could not load the databases");
  databases = () => json(names(NAMES));
  await userEvent.click(within(alert).getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("link", { name: "crm" })).toBeTruthy();
});
