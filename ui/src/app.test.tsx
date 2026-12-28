import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import { changeLocale } from "@/client/i18n";
import { pickOption } from "@/test-select";

type Reply = () => Response | Promise<Response>;

const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status });
const fail = (status: number, code: string, message?: string) => json(status, { error: { code, message } });

const TABLES_URL = "/c/k1/shop/public";
let replies: Record<string, Reply>;

vi.stubGlobal("fetch", (url: string, { method }: RequestInit) => {
  const reply = replies[`${method} ${url}`];
  return reply ? Promise.resolve().then(reply) : Promise.reject(new TypeError(`No reply for ${method} ${url}`));
});

function open(url: string) {
  history.replaceState(null, "", url);
  render(<App />);
}

const rowNames = () => screen.getAllByRole("rowheader").map((cell) => cell.textContent);

beforeEach(async () => {
  localStorage.clear();
  sessionStorage.clear();
  await changeLocale("en");
  replies = {
    "GET /api/profiles": () => json(200, []),
    "GET /api/connections/k1": () =>
      json(200, { id: "k1", system: "postgresql", server: "db.local:5432", username: "ann" }),
    "DELETE /api/connections/k1": () => new Response(null, { status: 204 }),
    "GET /api/connections/k1/databases": () => json(200, [{ name: "shop" }, { name: "my.db/x" }]),
    "GET /api/connections/k1/databases/shop/schemas": () =>
      json(200, [
        { name: "archive", tableCount: 0, isDefault: false },
        { name: "public", tableCount: 3, isDefault: true },
      ]),
    "GET /api/connections/k1/databases/shop/schemas/public/tables": () =>
      json(200, [
        { name: "orders", kind: "table", rowEstimate: 13109, dataBytes: 8192, indexBytes: 8192, totalBytes: 16384 },
        { name: "events", kind: "table", rowEstimate: 5, dataBytes: 2097152, indexBytes: 0, totalBytes: 2097152 },
        { name: "daily", kind: "view", rowEstimate: null, dataBytes: null, indexBytes: null, totalBytes: null },
      ]),
    "GET /api/connections/k1/databases/shop/schemas/archive/tables": () => json(200, []),
  };
});

test("choosing a database opens its default schema", async () => {
  open("/c/k1");
  await userEvent.type(await screen.findByRole("searchbox"), "SHO");
  expect(screen.queryByRole("link", { name: "my.db/x" })).toBeNull();
  await userEvent.click(screen.getByRole("link", { name: "shop" }));
  expect((await screen.findByRole("heading")).textContent).toBe("public");
  expect(location.pathname).toBe(TABLES_URL);
  expect(await screen.findByText("2 tables, 1 view, 2.0 MB")).toBeTruthy();
});

test("a direct link lists the tables, largest first, and sorts by a column", async () => {
  open(TABLES_URL);
  await screen.findByText("orders");
  expect(rowNames()).toEqual(["events", "orders", "dailyview"]);

  await userEvent.click(screen.getByRole("button", { name: "Rows" }));
  expect(rowNames()).toEqual(["orders", "events", "dailyview"]);
  expect(screen.getByRole("columnheader", { name: "Rows" }).getAttribute("aria-sort")).toBe("descending");
  expect(screen.getByRole("columnheader", { name: "Total" }).getAttribute("aria-sort")).toBe("none");
});

test("filters tables and can clear a filter that finds nothing", async () => {
  open(TABLES_URL);
  await screen.findByText("orders");
  await userEvent.type(screen.getByRole("searchbox", { name: "Filter by table name" }), "zzz");
  expect(await screen.findByText("No table matches this filter")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Clear filter" }));
  await waitFor(() => expect(rowNames()).toHaveLength(3));
});

test("switches schema from the header and shows an empty schema", async () => {
  open(TABLES_URL);
  await userEvent.click(await screen.findByRole("button", { name: "Change schema, now public" }));
  await userEvent.click(await screen.findByRole("menuitemradio", { name: "archive" }));
  expect(await screen.findByText("This schema has no tables")).toBeTruthy();
  expect(location.pathname).toBe("/c/k1/shop/archive");
});

test("a lost database connection shows the database message and recovers with Try again", async () => {
  const url = "GET /api/connections/k1/databases/shop/schemas/public/tables";
  const working = replies[url]!;
  replies[url] = () => fail(502, "CONNECTION.LOST", "terminating connection");
  open(TABLES_URL);
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("The connection to the database was lost");
  expect(alert.textContent).toContain("terminating connection");
  replies[url] = working;
  await userEvent.click(within(alert).getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("orders")).toBeTruthy();
});

test("says when the app itself does not answer", async () => {
  delete replies["GET /api/connections/k1/databases"];
  open("/c/k1");
  expect((await screen.findByRole("alert")).textContent).toContain("The app is not responding");
});

test("an unknown error code still gets a plain message", async () => {
  replies["GET /api/connections/k1/databases"] = () => fail(500, "SOMETHING.NEW");
  open("/c/k1");
  expect((await screen.findByRole("alert")).textContent).toContain("Something went wrong");
});

test("a connection that has ended goes back to the first page with a notice", async () => {
  for (const key of Object.keys(replies).filter((key) => key.startsWith("GET /api/connections"))) {
    replies[key] = () => fail(404, "CONNECTION.NOT_FOUND");
  }
  open(TABLES_URL);
  expect((await screen.findByText("This connection has ended. Please log in again.")).textContent).toBeTruthy();
  expect(location.pathname).toBe("/");
});

test("without an access token it only tells how to open the app", async () => {
  replies["GET /api/profiles"] = () => fail(401, "AUTH.TOKEN_REQUIRED");
  open("/");
  expect((await screen.findByRole("alert")).textContent).toContain("open the link it printed");
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
});

test("logging out closes the connection and leaves", async () => {
  const close = vi.fn(replies["DELETE /api/connections/k1"]!);
  replies["DELETE /api/connections/k1"] = close;
  open(TABLES_URL);
  await userEvent.click(await screen.findByRole("button", { name: "Log out" }));
  await waitFor(() => expect(location.pathname).toBe("/"));
  expect(close).toHaveBeenCalledOnce();
});

test("stays and says so when logging out fails", async () => {
  delete replies["DELETE /api/connections/k1"];
  open(TABLES_URL);
  await userEvent.click(await screen.findByRole("button", { name: "Log out" }));
  expect(await screen.findByText("Could not log out. Please try again.")).toBeTruthy();
  expect(location.pathname).toBe(TABLES_URL);
});

test("switches language and theme inside a connection", async () => {
  open(TABLES_URL);
  await screen.findByText("orders");
  await pickOption(screen.getByRole("combobox", { name: "Language" }), "Tiếng Việt");
  expect(await screen.findByText("2 bảng, 1 view, 2,0 MB")).toBeTruthy();
  const dark = screen.getByRole("button", { name: "Giao diện tối" });
  await userEvent.click(dark);
  expect(dark.getAttribute("aria-pressed")).toBe("true");
  expect(document.documentElement.classList.contains("dark")).toBe(true);
});
