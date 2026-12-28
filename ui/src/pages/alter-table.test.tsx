import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import type {
  ApprovedTableChange,
  Structure,
  StructureColumn,
  TableChange,
  TableChangePreview,
} from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";
import { pickOption } from "@/test-select";

const DATABASE = "/api/connections/k1/databases/port";
const BASE = `${DATABASE}/schemas/dock`;
type Answer = [status: number, body: unknown];

const column = (name: string, type: string, values: Partial<StructureColumn> = {}): StructureColumn => ({
  name,
  type,
  kind: "text",
  nullable: true,
  primaryKey: false,
  hasDefault: false,
  generated: false,
  ...values,
});

const refusal = (status: number, code: string, message?: string): Answer => [status, { error: { code, message } }];

let system: string;
let structure: Structure;
let calls: string[];
let previews: TableChange[];
let applied: ApprovedTableChange[];
let preview: () => Answer;
let apply: () => Answer;
const user = userEvent.setup();

const ready = (values: Partial<TableChangePreview> = {}): Answer => [
  200,
  { statements: [`ALTER TABLE "dock"."boat" ADD COLUMN "paint" text;`], destructive: false, ...values },
];

function answer(call: string, body: string): Answer {
  switch (call) {
    case "GET /api/connections/k1":
      return [
        200,
        {
          id: "k1",
          system,
          server: "db",
          username: "ann",
          capabilities: { sql: true, schemas: system === "postgresql", structure: true, alter: true, keys: false },
        },
      ];
    case `GET ${DATABASE}/types`:
      return [
        200,
        {
          groups: [
            { name: "number", types: ["bigint", "integer"] },
            { name: "text", types: ["text"] },
          ],
          defaultFunctions: ["now()"],
        },
      ];
    case `GET ${DATABASE}/schemas`:
      return [200, [{ name: "dock", tableCount: 2, isDefault: true }]];
    case `GET ${BASE}/tables`:
      return [200, ["boat", "crew"].map((name) => ({ name, kind: "table" }))];
    case `GET ${BASE}/tables/crew/columns`:
      return [200, { kind: "table", columns: [column("crew_id", "bigint")], rowKey: null }];
    case `GET ${BASE}/tables/boat/structure`:
    case `GET ${BASE}/tables/raft/structure`:
      return [200, structure];
    case `POST ${BASE}/tables/preview`:
      previews.push(JSON.parse(body));
      return preview();
    case `POST ${BASE}/tables/apply`:
      applied.push(JSON.parse(body));
      return apply();
    default:
      throw new TypeError(`No reply for ${call}`);
  }
}

vi.stubGlobal("fetch", async (url: string, { method = "GET", body }: RequestInit) => {
  const call = `${method} ${decodeURIComponent(url)}`;
  calls.push(call);
  const [status, value] = answer(call, String(body));
  return new Response(JSON.stringify(value), { status });
});

beforeEach(async () => {
  localStorage.clear();
  sessionStorage.clear();
  await changeLocale("en");
  system = "postgresql";
  calls = [];
  previews = [];
  applied = [];
  preview = () => ready();
  apply = () => [200, { statements: [] }];
  structure = {
    kind: "table",
    comment: null,
    columns: [
      column("id", "bigint", { nullable: false, identity: "always", generated: true }),
      column("label", "text"),
      column("feet", "numeric", { generated: true, default: "(id * 3)" }),
    ],
    indexes: [
      {
        name: "boat_pkey",
        columns: ["id"],
        unique: true,
        primary: true,
        method: "btree",
        definition: "CREATE UNIQUE INDEX boat_pkey ON dock.boat USING btree (id)",
      },
    ],
    foreignKeys: [],
    referencedBy: [],
    checks: [],
    triggers: [],
    partitions: [],
    createSql: "",
  };
});

const withColumn = (name: string): Structure => ({
  ...structure,
  columns: [...structure.columns, column(name, "text")],
});

async function open(path: string) {
  history.replaceState(null, "", path);
  render(<App />);
  await screen.findByRole("textbox", { name: "Table name" });
}
const openBoat = () => open("/c/k1/port/dock/boat/alter");
const press = (name: string | RegExp) => user.click(screen.getByRole("button", { name }));
const row = (name: string) => within(screen.getByRole("listitem", { name }));

async function addPaint() {
  await press("Add column");
  const added = row("Column without a name");
  await user.type(added.getByRole("textbox", { name: "Name" }), "paint");
  await user.type(row("Column paint").getByRole("textbox", { name: "Type" }), "text");
}

const draftNames = () => previews.at(-1)!.draft.columns.map(({ originalName, name }) => [originalName, name]);

test("previews the change, then applies exactly the statements that were shown", async () => {
  await openBoat();
  await addPaint();
  await press("Preview changes");
  expect(await screen.findByText(/ADD COLUMN "paint"/)).toBeTruthy();
  expect(screen.getByRole("heading", { name: "1 statement will run" })).toBeTruthy();
  expect(applied).toEqual([]);
  await press("Apply");
  await waitFor(() => expect(location.pathname).toBe("/c/k1/port/dock/boat/structure"));
  expect(applied).toEqual([
    { ...previews[0], expectedStatements: [`ALTER TABLE "dock"."boat" ADD COLUMN "paint" text;`] },
  ]);
  expect(draftNames()).toEqual([
    ["id", "id"],
    ["label", "label"],
    ["feet", "feet"],
    [null, "paint"],
  ]);
});

test("a column added by someone else stops the preview and is never dropped", async () => {
  await openBoat();
  await addPaint();
  structure = withColumn("cargo");
  await press("Preview changes");
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("This table changed after you opened it");
  expect(alert.textContent).toContain("Added columns: cargo");
  expect(previews).toEqual([]);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Preview changes" }).disabled).toBe(true);

  await press("Reload");
  expect(await screen.findByRole("listitem", { name: "Column cargo" })).toBeTruthy();
  expect(screen.queryByRole("listitem", { name: "Column paint" })).toBeNull();
  await press("Preview changes");
  await screen.findByRole("button", { name: "Apply" });
  expect(draftNames()).toContainEqual(["cargo", "cargo"]);
});

test("a column deleted or changed by someone else is named too", async () => {
  await openBoat();
  structure = {
    ...structure,
    columns: [{ ...structure.columns[0]!, type: "integer" }, structure.columns[2]!],
  };
  await press("Preview changes");
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("Deleted columns: label");
  expect(alert.textContent).toContain("Changed columns: id");
  expect(previews).toEqual([]);
});

test("a column added while the preview is being made is caught before anything is shown", async () => {
  await openBoat();
  preview = () => {
    structure = withColumn("cargo");
    return ready({ statements: [`ALTER TABLE "dock"."boat" DROP COLUMN "cargo";`], destructive: true });
  };
  await press("Preview changes");
  expect((await screen.findByRole("alert")).textContent).toContain("Added columns: cargo");
  expect(screen.queryByText(/DROP COLUMN/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Apply" })).toBeNull();
});

test.each(["preview", "apply"])("TABLE.CHANGED from %s shows the same notice", async (step) => {
  await openBoat();
  await addPaint();
  const refuse = () => {
    structure = withColumn("cargo");
    return refusal(409, "TABLE.CHANGED");
  };
  if (step === "preview") preview = refuse;
  else apply = refuse;
  await press("Preview changes");
  if (step === "apply") {
    await user.click(await screen.findByRole("button", { name: "Apply" }));
  }
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("Added columns: cargo");
  expect(within(alert).getByRole("button", { name: "Reload" })).toBeTruthy();
  expect(location.pathname).toBe("/c/k1/port/dock/boat/alter");
});

test("opening the editor reads the table again instead of trusting what was loaded before", async () => {
  history.replaceState(null, "", "/c/k1/port/dock/boat/structure");
  render(<App />);
  const link = await screen.findByRole("link", { name: "Alter" });
  structure = withColumn("cargo");
  await user.click(link);
  expect(await screen.findByRole("listitem", { name: "Column cargo" })).toBeTruthy();
});

test("deleting a column lists the loss and needs its own confirmation", async () => {
  structure.indexes.push({
    name: "boat_label_part",
    columns: ["id"],
    unique: false,
    primary: false,
    method: "btree",
    definition: "CREATE INDEX boat_label_part ON dock.boat USING btree (id) WHERE (label IS NOT NULL)",
  });
  preview = () => ready({ statements: [`ALTER TABLE "dock"."boat" DROP COLUMN "label";`], destructive: true });
  await openBoat();
  await press("Remove label");
  expect(row("Column label").getByText("will be deleted")).toBeTruthy();
  await press("Preview changes");
  const lost = within(await screen.findByRole("region", { name: "This will be lost" }));
  expect(lost.getAllByRole("definition").map(({ textContent }) => textContent)).toEqual(["label", "boat_label_part"]);
  expect(draftNames()).toEqual([
    ["id", "id"],
    ["feet", "feet"],
  ]);

  await press("Apply");
  const dialog = within(await screen.findByRole("alertdialog", { name: "Apply changes that lose data?" }));
  const confirm = dialog.getByRole<HTMLButtonElement>("button", { name: "Apply and lose this data" });
  expect(confirm.disabled).toBe(true);
  expect(dialog.getByText("boat_label_part")).toBeTruthy();
  await user.type(dialog.getByRole("textbox"), "boa{Enter}");
  expect(applied).toEqual([]);
  await user.type(dialog.getByRole("textbox"), "t");
  await user.click(confirm);
  await waitFor(() => expect(applied).toHaveLength(1));
});

test("cancelling the confirmation applies nothing", async () => {
  preview = () => ready({ statements: [`ALTER TABLE "dock"."boat" DROP COLUMN "label";`], destructive: true });
  await openBoat();
  await press("Remove label");
  await press("Preview changes");
  await user.click(await screen.findByRole("button", { name: "Apply" }));
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Cancel" }));
  await press("Back to editing");
  await press("Keep label");
  expect(applied).toEqual([]);
  await press("Preview changes");
  await screen.findByRole("button", { name: "Apply" });
  expect(draftNames()).toContainEqual(["label", "label"]);
});

test("a computed column has no default to edit", async () => {
  await openBoat();
  const feet = row("Column feet");
  expect(feet.getByText("Computed as (id * 3)")).toBeTruthy();
  expect(feet.queryByRole("combobox", { name: "Default" })).toBeNull();
});

test("creates a table with a key and a foreign key", async () => {
  preview = () => ready({ statements: [`CREATE TABLE "dock"."raft" ();`] });
  await open("/c/k1/port/dock/new/table");
  await press("Preview changes");
  expect(previews).toEqual([]);
  expect(document.activeElement).toBe(screen.getByRole("textbox", { name: "Table name" }));

  await user.type(screen.getByRole("textbox", { name: "Table name" }), "raft");
  const first = row("Column without a name");
  await user.click(first.getByRole("button", { name: "Choose a type" }));
  await user.click(await screen.findByRole("button", { name: /bigint/ }));
  await user.click(first.getByRole("checkbox", { name: "Auto increment" }));
  await user.type(first.getByRole("textbox", { name: "Name" }), "id");

  await press("Add index");
  const index = row("Index without a name");
  await user.click(index.getByRole("button", { name: "Add to index" }));
  await user.click(await screen.findByRole("button", { name: /^id/ }));

  await press("Add foreign key");
  const key = row("Foreign key without a name");
  await user.click(key.getByRole("button", { name: "Refers to table: Choose a table" }));
  await user.click(await screen.findByRole("button", { name: "crew" }));
  await user.click(key.getByRole("button", { name: "Column: Choose a column" }));
  await user.click(await screen.findByRole("button", { name: /^id/ }));
  await user.click(key.getByRole("button", { name: "Refers to column: Choose a column" }));
  await user.click(await screen.findByRole("button", { name: /crew_id/ }));
  await pickOption(key.getByRole("combobox", { name: "When the row is deleted" }), "CASCADE");

  await press("Preview changes");
  await screen.findByRole("button", { name: "Apply" });
  expect(previews).toEqual([
    {
      table: null,
      draft: {
        name: "raft",
        comment: null,
        columns: [
          {
            originalName: null,
            name: "id",
            type: "bigint",
            nullable: true,
            default: { kind: "none" },
            identity: true,
            comment: null,
          },
        ],
        indexes: [{ originalName: null, name: null, columns: ["id"], unique: true, primary: true }],
        foreignKeys: [
          {
            originalName: null,
            name: null,
            columns: ["id"],
            referencedSchema: "dock",
            referencedTable: "crew",
            referencedColumns: ["crew_id"],
            onUpdate: "NO ACTION",
            onDelete: "CASCADE",
          },
        ],
      },
    },
  ]);
  await press("Apply");
  await waitFor(() => expect(location.pathname).toBe("/c/k1/port/dock/raft/structure"));
});

test("a taken name is reported next to the name", async () => {
  await openBoat();
  preview = () => refusal(409, "TABLE.EXISTS", "crew");
  const name = screen.getByRole("textbox", { name: "Table name" });
  await user.clear(name);
  await user.type(name, "crew");
  await press("Preview changes");
  await waitFor(() => expect(name.getAttribute("aria-invalid")).toBe("true"));
  expect(screen.getByRole("alert").textContent).toBe("A table with this name already exists.");
});

test("MySQL shows how many statements had already run, and no schema to choose", async () => {
  system = "mysql";
  preview = () => ready({ statements: ["ALTER TABLE a;", "ALTER TABLE b;"] });
  apply = () => refusal(422, "QUERY.FAILED", "Duplicate entry\n1 of 2 statements had already run and cannot be undone");
  await openBoat();
  await press("Add foreign key");
  expect(screen.queryByRole("combobox", { name: "Schema" })).toBeNull();
  await press("Remove without a name");
  await press("Preview changes");
  await user.click(await screen.findByRole("button", { name: "Apply" }));
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("1 of 2 statements had already run");
  expect(alert.textContent).toMatch(/Duplicate entry$/);
});

test.each([
  ["mysql", "Auto increment needs a primary key or another index on this column. Add one under Indexes."],
  ["sqlite", "Auto increment needs a primary key on this column alone. Add one under Indexes."],
])("%s asks for a key on an auto increment column before anything is sent", async (name, text) => {
  system = name;
  await open("/c/k1/port/dock/new/table");
  await user.type(screen.getByRole("textbox", { name: "Table name" }), "raft");
  const column = row("Column without a name");
  await user.type(column.getByRole("textbox", { name: "Type" }), "integer");
  await user.click(column.getByRole("checkbox", { name: "Auto increment" }));
  await user.type(column.getByRole("textbox", { name: "Name" }), "id");
  await press("Preview changes");

  const tick = row("Column id").getByRole("checkbox", { name: "Auto increment" });
  expect(screen.getByRole("alert").textContent).toBe(text);
  expect(tick.getAttribute("aria-describedby")).toBe(screen.getByRole("alert").id);
  expect(document.activeElement).toBe(tick);
  expect(previews).toEqual([]);

  await press("Add index");
  await user.click(row("Index without a name").getByRole("button", { name: "Add to index" }));
  await user.click(await screen.findByRole("button", { name: /^id/ }));
  expect(screen.queryByRole("alert")).toBeNull();
  await press("Preview changes");
  await screen.findByRole("button", { name: "Apply" });
});

test("SQLite has no comments to edit", async () => {
  system = "sqlite";
  await openBoat();
  expect(screen.queryByRole("textbox", { name: "Table comment" })).toBeNull();
  expect(screen.queryByRole("textbox", { name: "Comment" })).toBeNull();
});

test("a view cannot be altered", async () => {
  structure = { ...structure, kind: "view" };
  history.replaceState(null, "", "/c/k1/port/dock/boat/alter");
  render(<App />);
  expect(await screen.findByText("This table cannot be altered here")).toBeTruthy();
  cleanup();
  history.replaceState(null, "", "/c/k1/port/dock/boat/structure");
  render(<App />);
  await screen.findByRole("heading", { name: "boat" });
  expect(screen.queryByRole("link", { name: "Alter" })).toBeNull();
});

test("asks before leaving with changes, also from the preview", async () => {
  await openBoat();
  await press("Remove label");
  await press("Cancel");
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Cancel" }));
  expect(row("Column label").getByText("will be deleted")).toBeTruthy();

  await press("Preview changes");
  await screen.findByRole("button", { name: "Apply" });
  await user.click(screen.getByRole("link", { name: "Tables" }));
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Discard" }));
  await waitFor(() => expect(location.pathname).toBe("/c/k1/port/dock"));
});

test("leaves at once when nothing was changed", async () => {
  await openBoat();
  await press("Cancel");
  await waitFor(() => expect(location.pathname).toBe("/c/k1/port/dock/boat/structure"));
  expect(screen.queryByRole("alertdialog")).toBeNull();
});
