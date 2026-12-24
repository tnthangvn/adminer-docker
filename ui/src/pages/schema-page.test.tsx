import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import type { SchemaGraph, Structure } from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";

const BASE = "/api/connections/k1/databases/shop/schemas/public";
const column = (name: string, rest = {}) => ({
  name,
  type: "bigint",
  kind: "number" as const,
  nullable: false,
  primaryKey: false,
  hasDefault: false,
  generated: false,
  ...rest,
});

const GRAPH: SchemaGraph = {
  tables: ["vessel", "cargo", "schema"].map((name) => ({ name, kind: "table", columns: [column("id")] })),
  foreignKeys: [
    {
      name: "cargo_vessel",
      table: "cargo",
      columns: ["vessel_id"],
      referencedSchema: "public",
      referencedTable: "vessel",
      referencedColumns: ["id"],
      unique: false,
    },
  ],
};

const CARGO: Structure = {
  kind: "partitionedTable",
  comment: "Everything on board",
  columns: [
    column("id", { primaryKey: true, identity: "always", generated: true }),
    column("vessel_id", { nullable: true, comment: "Who carries it" }),
    column("state", {
      type: "cargo_state",
      kind: "enum",
      enumValues: ["loaded", "lost"],
      default: "'loaded'::cargo_state",
    }),
    column("total", { generated: true, default: "(weight * 2)" }),
    column("code", { type: "text", kind: "text", collation: "C" }),
  ],
  indexes: [
    {
      name: "cargo_pkey",
      columns: ["id"],
      unique: true,
      primary: true,
      method: "btree",
      definition: "CREATE UNIQUE INDEX cargo_pkey ON public.cargo USING btree (id)",
    },
    {
      name: "cargo_lost",
      columns: ["lower(code)"],
      unique: false,
      primary: false,
      method: "gin",
      definition: "CREATE INDEX cargo_lost ON public.cargo USING gin (lower(code)) WHERE (total > 1)",
    },
  ],
  foreignKeys: [
    {
      name: "cargo_vessel",
      columns: ["vessel_id"],
      referencedSchema: "public",
      referencedTable: "vessel",
      referencedColumns: ["id"],
      onUpdate: "NO ACTION",
      onDelete: "SET NULL",
    },
  ],
  referencedBy: [
    { schema: "archive", table: "claim", name: "claim_cargo", columns: ["cargo_id"], referencedColumns: ["id"] },
  ],
  checks: [{ name: "cargo_total", definition: "CHECK (total >= 0)" }],
  triggers: [
    {
      name: "cargo_touch",
      definition: "CREATE TRIGGER cargo_touch BEFORE UPDATE ON public.cargo EXECUTE FUNCTION touch()",
    },
  ],
  partitionKey: "RANGE (id)",
  partitions: ["cargo_old"],
  viewDefinition: null,
  createSql: "CREATE TABLE public.cargo (\n    id bigint\n);",
};
const VIEW: Structure = {
  ...CARGO,
  kind: "view",
  comment: null,
  columns: [column("id")],
  indexes: [],
  foreignKeys: [],
  referencedBy: [],
  checks: [],
  triggers: [],
  partitionKey: null,
  partitions: [],
  viewDefinition: " SELECT id FROM cargo;",
  createSql: "CREATE VIEW public.afloat AS SELECT id FROM cargo;",
};

let isFailing: boolean;

vi.stubGlobal(
  "ResizeObserver",
  class {
    observe() {}
    unobserve() {}
    disconnect() {}
  },
);
vi.stubGlobal("fetch", async (url: string) => {
  const json = (value: unknown, status = 200) => new Response(JSON.stringify(value), { status });
  if (isFailing && /graph|structure/.test(url)) return json({ error: { code: "TABLE.NOT_FOUND" } }, 404);
  if (url === "/api/connections/k1") return json({ id: "k1", system: "postgresql", server: "db", username: "ann" });
  if (url === `${BASE}/graph`) return json(GRAPH);
  if (url === `${BASE}/tables`) return json([{ name: "cargo", kind: "table" }]);
  if (url === `${BASE}/tables/cargo/structure`) return json(CARGO);
  if (url === `${BASE}/tables/afloat/structure`) return json(VIEW);
  throw new TypeError(`No reply for ${url}`);
});

beforeEach(async () => {
  localStorage.clear();
  await changeLocale("en");
  isFailing = false;
});

const open = (path: string) => {
  history.replaceState(null, "", `/c/k1/shop/public${path}`);
  render(<App />);
};
const nav = () => screen.getByRole("navigation", { name: "Database" });

test("the diagram opens the structure of a table", async () => {
  open("/schema?table=vessel");
  const details = await screen.findByRole("complementary", { name: "Table details" });
  expect(within(details).getByRole("heading", { name: "vessel" })).toBeTruthy();
  expect(within(nav()).getByRole("link", { current: "page" }).textContent).toBe("Schema");
  await userEvent.click(within(details).getByRole("button", { name: /cargo/ }));
  await userEvent.click(
    within(screen.getByRole("complementary", { name: "Table details" })).getByRole("button", { name: "Structure" }),
  );
  await waitFor(() => expect(within(nav()).getByRole("link", { current: "page" }).textContent).toBe("Tables"));
  expect(location.pathname).toBe("/c/k1/shop/public/cargo/structure");
});

test("shows why the diagram did not load and tries again", async () => {
  isFailing = true;
  open("/schema");
  expect((await screen.findByRole("alert")).textContent).toContain("Could not load the diagram");
  isFailing = false;
  await userEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("group", { name: "Schema diagram" })).toBeTruthy();
});

test("shows every part of a table and links both ways", async () => {
  open("/cargo/structure");
  const table = await screen.findByRole("table", { name: "Column" });
  const texts = within(table)
    .getAllByRole("row")
    .slice(1)
    .map((row) => [...row.children].map((cell) => cell.textContent));
  expect(texts).toEqual([
    ["id", "bigint", "", "primary keyidentity, always set by the database"],
    ["vessel_idWho carries it", "bigint", "null", "→ vessel"],
    ["state", "cargo_stateloaded, lost", "", "default 'loaded'::cargo_state"],
    ["total", "bigint", "", "computed as (weight * 2)"],
    ["code", "textcollation C", "", ""],
  ]);
  const section = (name: string) => screen.getByRole("heading", { name }).parentElement!.textContent;
  expect(section("References")).toBe("Referencesvessel_id → vessel (id)on delete set null");
  expect(section("Referenced by")).toBe("Referenced byarchive.claim (cargo_id)");
  expect(section("Indexes")).toContain("idcargo_pkeyprimary");
  expect(section("Indexes")).toContain("lower(code) WHERE (total > 1)cargo_lostindex, gin");
  expect(section("Checks")).toContain("CHECK (total >= 0)");
  expect(section("Triggers")).toContain("CREATE TRIGGER cargo_touch");
  expect(section("Partitions")).toBe("PartitionsSplit by RANGE (id)cargo_old");
  const pathOf = (name: string) => screen.getByRole("link", { name }).getAttribute("href");
  expect(pathOf("archive.claim")).toBe("/c/k1/shop/archive/claim/structure");
  expect(pathOf("Data")).toBe("/c/k1/shop/public/cargo");
  expect(pathOf("Show on diagram")).toBe("/c/k1/shop/public/schema?table=cargo");
});

test("copies the CREATE statement exactly", async () => {
  const user = userEvent.setup();
  open("/cargo/structure");
  const block = await screen.findByRole("region", { name: "CREATE statement" });
  await user.click(within(block).getByRole("button", { name: "Copy" }));
  expect(await within(block).findByText("Copied")).toBeTruthy();
  expect(await navigator.clipboard.readText()).toBe(CARGO.createSql);
});

test("a view shows its query and no sections that cannot apply", async () => {
  open("/afloat/structure");
  expect((await screen.findByRole("region", { name: "View query" })).textContent).toContain("SELECT id FROM cargo;");
  for (const name of ["References", "Referenced by", "Indexes", "Partitions"]) {
    expect(screen.queryByRole("heading", { name })).toBeNull();
  }
  expect(screen.queryByRole("link", { name: "Show on diagram" })).toBeNull();
});

test("a table that is gone says so", async () => {
  isFailing = true;
  open("/cargo/structure");
  expect((await screen.findByRole("alert")).textContent).toContain("Could not open this table");
});
