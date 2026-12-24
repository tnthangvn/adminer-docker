import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ComponentType } from "react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { expect, test, vi } from "vitest";
import { AlterTablePage } from "@/pages/alter-table-page";
import { DatabasePage } from "@/pages/database-page";
import { DatabasesPage } from "@/pages/databases-page";
import { ExportPage } from "@/pages/export-page";
import { ImportPage } from "@/pages/import-page";
import { NewTablePage } from "@/pages/new-table-page";
import { RedisCommandPage } from "@/pages/redis-command-page";
import { RedisDatabasesPage } from "@/pages/redis-databases-page";
import { RedisKeysPage } from "@/pages/redis-keys-page";
import { SchemaPage } from "@/pages/schema-page";
import { SqlPage } from "@/pages/sql-page";
import { StructurePage } from "@/pages/structure-page";
import { TablePage } from "@/pages/table-page";
import { TablesPage } from "@/pages/tables-page";

const Typed = vi.hoisted(() => () => <input />);
vi.mock("@/ui/organisms/alter/alter-table", () => ({ AlterTable: Typed, NewTable: Typed }));
vi.mock("@/ui/organisms/database-list", () => ({ DatabaseList: Typed }));
vi.mock("@/ui/organisms/export-form/schema-export", () => ({ SchemaExport: Typed }));
vi.mock("@/ui/organisms/import-form/schema-import", () => ({ SchemaImport: Typed }));
vi.mock("@/ui/organisms/redis/command-console", () => ({ CommandConsole: Typed }));
vi.mock("@/ui/organisms/redis/key-browser", () => ({ KeyBrowser: Typed }));
vi.mock("@/ui/organisms/redis/redis-databases", () => ({ RedisDatabases: Typed }));
vi.mock("@/ui/organisms/schema-diagram", () => ({ SchemaDiagram: Typed }));
vi.mock("@/ui/organisms/schema-redirect", () => ({ SchemaRedirect: Typed }));
vi.mock("@/ui/organisms/sql-editor/sql-console", () => ({ SqlConsole: Typed }));
vi.mock("@/ui/organisms/structure/table-structure", () => ({ TableStructure: Typed }));
vi.mock("@/ui/organisms/table-data/table-data", () => ({ TableData: Typed }));
vi.mock("@/ui/organisms/table-data/table-sidebar", () => ({ TableSidebar: Typed }));
vi.mock("@/ui/organisms/table-list", () => ({ TableList: Typed }));

const pages: Record<string, ComponentType> = {
  AlterTablePage,
  DatabasePage,
  DatabasesPage,
  ExportPage,
  ImportPage,
  NewTablePage,
  RedisCommandPage,
  RedisDatabasesPage,
  RedisKeysPage,
  SchemaPage,
  SqlPage,
  StructurePage,
  TablePage,
  TablesPage,
};

test.each(Object.entries(pages))("%s starts over on another connection", async (_, Page) => {
  const router = createMemoryRouter([{ path: "/:connectionId/:database/:schema/:table", element: <Page /> }], {
    initialEntries: ["/k1/0/public/orders"],
  });
  render(<RouterProvider router={router} />);
  const inputs = () => screen.getAllByRole<HTMLInputElement>("textbox");
  for (const input of inputs()) await userEvent.type(input, "typed for k1");
  await act(() => router.navigate("/k2/0/public/orders"));
  expect(inputs().map(({ value }) => value)).toEqual(inputs().map(() => ""));
});
