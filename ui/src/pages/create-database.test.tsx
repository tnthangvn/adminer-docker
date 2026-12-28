import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import type { ApprovedDatabase, DatabaseDraft, DatabaseOptions } from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";
import { optionsOf, pickOption } from "@/test-select";

const BASE = "/api/connections/k1";
const width = window.innerWidth;
const user = userEvent.setup();

let system: "postgresql" | "mysql" | "sqlite";
let isAllowed: boolean;
let names: string[];
let failure: { code: string; message?: string; status: number } | undefined;
let created: ApprovedDatabase[];

const json = (value: unknown, status = 200) => new Response(JSON.stringify(value), { status });
const quote = (name: string) => `"${name.replaceAll('"', '""')}"`;

function write({ name, ...options }: DatabaseDraft) {
  const parts = Object.entries(options).filter(([, value]) => value);
  return `CREATE DATABASE ${quote(name)}${parts.map(([key, value]) => ` ${key.toUpperCase()} ${value}`).join("")};`;
}

function optionsFor(): DatabaseOptions {
  if (system === "mysql") {
    return {
      names: [...names, "mysql"],
      ignoresCase: false,
      owners: [],
      defaultOwner: null,
      templates: [],
      defaultTemplate: null,
      encodings: [
        { name: "latin1", defaultCollation: "latin1_swedish_ci" },
        { name: "utf8mb4", defaultCollation: "utf8mb4_0900_ai_ci" },
      ],
      defaultEncoding: "utf8mb4",
      collations: [
        { name: "latin1_bin", encoding: "latin1" },
        { name: "utf8mb4_bin", encoding: "utf8mb4" },
      ],
      defaultCollation: "utf8mb4_0900_ai_ci",
    };
  }
  const locale = { encoding: "UTF8", collation: "en_US.utf8", ctype: "en_US.utf8" };
  return {
    names: [...names, "hidden"],
    ignoresCase: false,
    owners: ["ann", "bob"],
    defaultOwner: "ann",
    templates: ["template0", "template1", "base"].map((name) => ({ name, ...locale })),
    defaultTemplate: "template1",
    encodings: ["LATIN1", "UTF8"].map((name) => ({ name, defaultCollation: null })),
    defaultEncoding: "UTF8",
    collations: [
      { name: "C", encoding: null },
      { name: "en_US.utf8", encoding: "UTF8" },
    ],
    defaultCollation: "en_US.utf8",
  };
}

vi.stubGlobal("fetch", async (url: string, options?: RequestInit) => {
  const body = options?.body ? JSON.parse(String(options.body)) : undefined;
  if (url === BASE) {
    const capabilities = { sql: true, schemas: true, keys: false, dropDatabases: isAllowed };
    return json({
      id: "k1",
      system,
      server: "db",
      username: "ann",
      capabilities: { ...capabilities, createDatabases: isAllowed, serverSql: isAllowed },
    });
  }
  if (url === `${BASE}/database-options`) return json(optionsFor());
  if (url === `${BASE}/databases/preview`) return json({ statement: write(body) });
  if (url === `${BASE}/databases` && options?.method === "POST") {
    created.push(body);
    if (failure) return json({ error: failure }, failure.status);
    names = [...names, body.name];
    return json({ name: body.name, isProtected: false });
  }
  if (url === `${BASE}/databases`) return json(names.map((name) => ({ name, isProtected: false })));
  if (url === `${BASE}/database-sizes`) return json(names.map((name) => ({ name, sizeBytes: 1024 })));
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
  isAllowed = true;
  names = ["crm", "shop"];
  failure = undefined;
  created = [];
});

afterEach(() => {
  window.innerWidth = width;
});

function open(url = "/c/k1") {
  history.replaceState(null, "", url);
  render(<App />);
}

async function openDialog() {
  await user.click(await screen.findByRole("button", { name: "Create database…" }));
  return within(await screen.findByRole("alertdialog", { name: "Create database" }));
}
const nameField = () => screen.getByRole("textbox", { name: "Database name" });
const submit = () => user.click(screen.getByRole("button", { name: "Create database" }));

test("creates a database from its name alone, marks it and offers to open it", async () => {
  open();
  await user.type(await screen.findByRole("searchbox"), "crm");
  await openDialog();
  expect(document.activeElement).toBe(nameField());
  await user.type(nameField(), "Shop 2");
  expect(screen.getByText('In SQL this name has to be written as "Shop 2".')).toBeTruthy();
  expect(await screen.findByText('CREATE DATABASE "Shop 2";')).toBeTruthy();
  await user.keyboard("{Enter}");

  const link = await screen.findByRole("link", { name: "Open Shop 2" });
  expect(created).toEqual([
    {
      name: "Shop 2",
      owner: null,
      template: null,
      encoding: null,
      collation: null,
      ctype: null,
      expectedStatement: 'CREATE DATABASE "Shop 2";',
    },
  ]);
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.getByText("Created Shop 2")).toBeTruthy();
  await waitFor(() => expect(document.activeElement).toBe(link));
  const row = (await screen.findByRole("link", { name: "Shop 2" })).closest("tr")!;
  expect(within(row).getByText("new")).toBeTruthy();
  expect(screen.getByRole("link", { name: "shop" })).toBeTruthy();
  await user.click(link);
  await waitFor(() => expect(location.pathname).toBe("/c/k1/Shop%202/public"));
});

test("checks the name while it is typed", async () => {
  open();
  const dialog = await openDialog();
  await submit();
  expect(dialog.getByRole("alert").textContent).toBe("Enter a name.");
  expect(dialog.getByText("Enter a name to see the statement.")).toBeTruthy();
  await user.type(nameField(), "hidden");
  expect((await dialog.findByRole("alert")).textContent).toBe("There is already a database with this name.");
  expect(nameField().getAttribute("aria-invalid")).toBe("true");
  expect(dialog.queryByText("Enter a name to see the statement.")).toBeNull();
  await user.clear(nameField());
  await user.paste("đ".repeat(32));
  expect(dialog.getByRole("alert").textContent).toBe("This name is too long: 64 bytes, at most 63.");
  await submit();
  expect(created).toEqual([]);
});

test("takes template0 for another encoding and a collation that fits it", async () => {
  open();
  const dialog = await openDialog();
  await user.type(nameField(), "old");
  await user.click(dialog.getByRole("button", { name: "More options" }));
  expect(dialog.getByRole("combobox", { name: "Owner" }).textContent).toBe("Default: ann");
  expect(await optionsOf(dialog.getByRole("combobox", { name: "Collation" }))).toEqual(["Default: en_US.utf8", "C"]);
  await pickOption(dialog.getByRole("combobox", { name: "Owner" }), "bob");
  await pickOption(dialog.getByRole("combobox", { name: "Encoding" }), "LATIN1");
  expect(dialog.getByRole("combobox", { name: "Template" }).textContent).toBe("Default: template0");
  expect(dialog.getByRole("combobox", { name: "Collation" }).textContent).toBe("C");
  expect(dialog.getByText(/needs template0/)).toBeTruthy();
  await dialog.findByText('CREATE DATABASE "old" OWNER bob ENCODING LATIN1 COLLATION C CTYPE C;');
  await submit();
  await screen.findByRole("link", { name: "Open old" });
  expect(created[0]).toMatchObject({ owner: "bob", encoding: "LATIN1", collation: "C", ctype: "C", template: null });
});

test("a copied template keeps its own encoding", async () => {
  open();
  const dialog = await openDialog();
  await user.type(nameField(), "copy");
  await user.click(dialog.getByRole("button", { name: "More options" }));
  await pickOption(dialog.getByRole("combobox", { name: "Collation" }), "C");
  await pickOption(dialog.getByRole("combobox", { name: "Template" }), "base");
  const encoding = dialog.getByRole("combobox", { name: "Encoding" });
  expect((encoding as HTMLButtonElement).disabled).toBe(true);
  expect(dialog.getByText(/come from base/)).toBeTruthy();
  expect(await dialog.findByText('CREATE DATABASE "copy" TEMPLATE base;')).toBeTruthy();
});

test("filters the collations of MySQL by character set", async () => {
  system = "mysql";
  open();
  const dialog = await openDialog();
  await user.click(dialog.getByRole("button", { name: "More options" }));
  expect(dialog.queryByRole("combobox", { name: "Owner" })).toBeNull();
  const collation = () => dialog.getByRole("combobox", { name: "Collation" });
  expect(await optionsOf(collation())).toEqual(["Default: utf8mb4_0900_ai_ci", "utf8mb4_bin"]);
  await pickOption(dialog.getByRole("combobox", { name: "Character set" }), "latin1");
  expect(await optionsOf(collation())).toEqual(["Default: latin1_swedish_ci", "latin1_bin"]);
});

test("keeps the form and says why the server refused", async () => {
  failure = { code: "DATABASE.NOT_PERMITTED", message: "permission denied to create database", status: 422 };
  open();
  const dialog = await openDialog();
  await user.type(nameField(), "shop2");
  await dialog.findByText('CREATE DATABASE "shop2";');
  await submit();
  expect(await dialog.findByText("This user may not create a database like this.")).toBeTruthy();
  expect(dialog.getByText("permission denied to create database")).toBeTruthy();
  expect((nameField() as HTMLInputElement).value).toBe("shop2");
  await user.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  const button = screen.getByRole("button", { name: "Create database…" });
  await waitFor(() => expect(document.activeElement).toBe(button));
});

test("offers both ways on when there is no database yet", async () => {
  names = [];
  open();
  expect(await screen.findByText("There are no databases to open")).toBeTruthy();
  expect(screen.getAllByRole("button", { name: "Create database…" })).toHaveLength(1);
  expect(screen.getByRole("link", { name: "Run SQL" }).getAttribute("href")).toBe("/sql/k1");
});

test("the database menu of the header leads to the form, and only once", async () => {
  open("/c/k1/shop/public");
  await user.click(await screen.findByRole("button", { name: "Change database, now shop" }));
  await user.click(await screen.findByRole("button", { name: "Create database…" }));
  await screen.findByRole("alertdialog", { name: "Create database" });
  expect(location.pathname).toBe("/c/k1");
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  await waitFor(() => expect(history.state?.usr ?? null).toBeNull());
});

test("offers nothing where the server cannot create databases", async () => {
  isAllowed = false;
  system = "sqlite";
  open();
  await screen.findByRole("link", { name: "shop" });
  expect(screen.queryByRole("button", { name: "Create database…" })).toBeNull();
  expect(screen.queryByRole("link", { name: "Run SQL" })).toBeNull();
});
