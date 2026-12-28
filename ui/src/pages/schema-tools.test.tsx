import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import { changeLocale } from "@/client/i18n";
import { optionsOf, pickOption } from "@/test-select";

const DATABASE = "/api/connections/k1/databases/port";
type Answer = [status: number, body?: unknown];

let hasSchemas: boolean;
let schemas: Record<string, string[]>;
let changes: { call: string; body?: unknown }[];
let refusal: Answer | undefined;
const user = userEvent.setup();

function answer(call: string, body: unknown): Answer {
  if (call === "GET /api/connections/k1") {
    const capabilities = { sql: true, schemas: hasSchemas, structure: true, alter: true, keys: false };
    return [200, { id: "k1", system: "postgresql", server: "db", username: "ann", capabilities }];
  }
  if (call === `GET ${DATABASE}/schemas`) {
    return [
      200,
      Object.keys(schemas).map((name, index) => ({ name, tableCount: schemas[name]!.length, isDefault: index === 0 })),
    ];
  }
  const [, schema = "", end] = /^GET .*\/schemas\/([^/]+)\/(tables|graph)$/.exec(call) ?? [];
  if (end === "tables") return [200, schemas[schema]!.map((name) => ({ name, kind: "table" }))];
  if (end === "graph") return [200, { tables: [], foreignKeys: [] }];
  if (call.startsWith("GET")) throw new TypeError(`No reply for ${call}`);
  changes.push({ call, body });
  return refusal ?? [204];
}

vi.stubGlobal("fetch", async (url: string, { method = "GET", body }: RequestInit) => {
  const [status, value] = answer(`${method} ${decodeURIComponent(url)}`, body && JSON.parse(String(body)));
  return new Response(status === 204 ? null : JSON.stringify(value), { status });
});

beforeEach(async () => {
  localStorage.clear();
  await changeLocale("en");
  hasSchemas = true;
  schemas = { dock: ["boat", "crew"], yard: ["crane"] };
  changes = [];
  refusal = undefined;
});

async function open(schema: string) {
  history.replaceState(null, "", `/c/k1/port/${schema}`);
  render(<App />);
  await screen.findByRole("link", { name: "New table" });
}

async function choose(item: string) {
  await user.click(screen.getByRole("button", { name: "Schema actions" }));
  await user.click(await screen.findByRole("menuitem", { name: item }));
  return within(await screen.findByRole("alertdialog"));
}

test("creates a schema and opens it", async () => {
  await open("dock");
  const dialog = await choose("New schema…");
  await user.click(dialog.getByRole("button", { name: "Create schema" }));
  expect(dialog.getByRole("alert").textContent).toBe("Enter a name.");
  expect(changes).toEqual([]);
  schemas.pier = [];
  await user.type(dialog.getByRole("textbox"), " pier {Enter}");
  await waitFor(() => expect(location.pathname).toBe("/c/k1/port/pier"));
  expect(changes).toEqual([{ call: `POST ${DATABASE}/schemas`, body: { name: "pier" } }]);
});

test("dropping a schema lists its tables as they are now and needs its name", async () => {
  await open("dock");
  await screen.findByRole("link", { name: "boat" });
  schemas.dock!.push("anchor");
  const dialog = await choose("Drop this schema…");
  expect(await dialog.findByText("boat, crew, anchor")).toBeTruthy();
  const drop = dialog.getByRole<HTMLButtonElement>("button", { name: "Drop schema" });
  await user.type(dialog.getByRole("textbox"), "Dock{Enter}");
  expect(drop.disabled).toBe(true);
  expect(changes).toEqual([]);

  refusal = [422, { error: { code: "QUERY.FAILED", message: "schema dock is not empty" } }];
  await user.clear(dialog.getByRole("textbox"));
  await user.type(dialog.getByRole("textbox"), "dock");
  await user.click(drop);
  expect((await dialog.findAllByRole("alert"))[0]!.textContent).toContain("schema dock is not empty");

  refusal = undefined;
  await user.click(dialog.getByRole("checkbox", { name: /Also drop everything in it/ }));
  delete schemas.dock;
  await user.click(drop);
  await waitFor(() => expect(location.pathname).toBe("/c/k1/port/yard"));
  expect(changes.map(({ call }) => call)).toEqual([
    `DELETE ${DATABASE}/schemas/dock?cascade=false`,
    `DELETE ${DATABASE}/schemas/dock?cascade=true`,
  ]);
});

test("moves the chosen tables to another schema", async () => {
  await open("dock");
  await user.click(await screen.findByRole("checkbox", { name: "Select boat" }));
  await user.click(screen.getByRole("button", { name: "Move…" }));
  const dialog = within(await screen.findByRole("alertdialog", { name: "Move boat to another schema" }));
  const target = dialog.getByRole("combobox", { name: "New schema" });
  await waitFor(async () => expect(await optionsOf(target)).toEqual(["Choose a schema", "yard"]));
  await pickOption(target, "yard");
  schemas = { dock: ["crew"], yard: ["crane", "boat"] };
  await user.click(dialog.getByRole("button", { name: "Move" }));
  expect(await screen.findByText("Moved 1 table to yard")).toBeTruthy();
  await waitFor(() => expect(screen.queryByRole("link", { name: "boat" })).toBeNull());
  expect(changes).toEqual([
    { call: `POST ${DATABASE}/schemas/dock/tables/move`, body: { tables: ["boat"], toSchema: "yard" } },
  ]);
});

test("a database without schemas shows its own name and no schema to choose or move to", async () => {
  hasSchemas = false;
  schemas = { "-": ["boat"] };
  await open("-");
  expect(await screen.findByRole("heading", { level: 1, name: "port" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Change schema/ })).toBeNull();
  expect(screen.queryByRole("button", { name: "Schema actions" })).toBeNull();
  await user.click(await screen.findByRole("checkbox", { name: "Select boat" }));
  expect(screen.queryByRole("button", { name: "Move…" })).toBeNull();
});
