import { type ComponentType, lazy, useState } from "react";
import { createBrowserRouter, Route, Routes } from "react-router";
import { RouterProvider } from "react-router/dom";
import { AppProviders } from "@/client/providers/app-providers";
import { AppPage } from "@/pages/app-page";
import { ConnectPage } from "@/pages/connect-page";
import { CrashPage } from "@/pages/crash-page";
import { DatabasePage } from "@/pages/database-page";
import { DatabasesPage } from "@/pages/databases-page";
import { NotFoundPage } from "@/pages/not-found-page";
import { PasswordGate } from "@/pages/password-gate";
import { TablesPage } from "@/pages/tables-page";
import { UnsavedChangesGate } from "@/ui/organisms/unsaved-changes-gate";

const lazyPage = (load: () => Promise<ComponentType>) => lazy(async () => ({ default: await load() }));

const AlterTablePage = lazyPage(async () => (await import("@/pages/alter-table-page")).AlterTablePage);
const ExportPage = lazyPage(async () => (await import("@/pages/export-page")).ExportPage);
const ImportPage = lazyPage(async () => (await import("@/pages/import-page")).ImportPage);
const NewTablePage = lazyPage(async () => (await import("@/pages/new-table-page")).NewTablePage);
const RedisCommandPage = lazyPage(async () => (await import("@/pages/redis-command-page")).RedisCommandPage);
const RedisDatabasesPage = lazyPage(async () => (await import("@/pages/redis-databases-page")).RedisDatabasesPage);
const RedisKeysPage = lazyPage(async () => (await import("@/pages/redis-keys-page")).RedisKeysPage);
const SchemaPage = lazyPage(async () => (await import("@/pages/schema-page")).SchemaPage);
const ServerSqlPage = lazyPage(async () => (await import("@/pages/server-sql-page")).ServerSqlPage);
const SqlPage = lazyPage(async () => (await import("@/pages/sql-page")).SqlPage);
const StructurePage = lazyPage(async () => (await import("@/pages/structure-page")).StructurePage);
const TablePage = lazyPage(async () => (await import("@/pages/table-page")).TablePage);

export function App() {
  const [router] = useState(() =>
    createBrowserRouter([{ path: "*", element: <AppRoutes />, errorElement: <CrashPage /> }]),
  );
  return <RouterProvider router={router} />;
}

function AppRoutes() {
  return (
    <AppProviders>
      <UnsavedChangesGate>
        <PasswordGate>
          <Routes>
            <Route path="/" element={<ConnectPage />} />
            <Route path="/c/:connectionId" element={<AppPage />}>
              <Route index element={<DatabasesPage />} />
              <Route path=":database" element={<DatabasePage />} />
              <Route path=":database/:schema" element={<TablesPage />} />
              <Route path=":database/:schema/schema" caseSensitive element={<SchemaPage />} />
              <Route path=":database/:schema/sql" caseSensitive element={<SqlPage />} />
              <Route path=":database/:schema/import" caseSensitive element={<ImportPage />} />
              <Route path=":database/:schema/export" caseSensitive element={<ExportPage />} />
              <Route path=":database/:schema/:table" element={<TablePage />} />
              <Route path=":database/:schema/:table/data" element={<TablePage />} />
              <Route path=":database/:schema/:table/structure" element={<StructurePage />} />
              <Route path=":database/:schema/:table/alter" element={<AlterTablePage />} />
              <Route path=":database/:schema/new/table" caseSensitive element={<NewTablePage />} />
            </Route>
            <Route path="/sql/:connectionId" element={<AppPage />}>
              <Route index element={<ServerSqlPage />} />
            </Route>
            <Route path="/r/:connectionId" element={<AppPage />}>
              <Route index element={<RedisDatabasesPage />} />
              <Route path=":database" element={<RedisKeysPage />} />
              <Route path=":database/command" element={<RedisCommandPage />} />
            </Route>
            <Route path="*" element={<NotFoundPage />} />
          </Routes>
        </PasswordGate>
      </UnsavedChangesGate>
    </AppProviders>
  );
}
