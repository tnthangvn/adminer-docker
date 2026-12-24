import { BrowserRouter, Route, Routes } from "react-router";
import { AppProviders } from "@/client/providers/app-providers";
import { AppPage } from "@/pages/app-page";
import { ConnectPage } from "@/pages/connect-page";
import { DatabasePage } from "@/pages/database-page";
import { DatabasesPage } from "@/pages/databases-page";
import { NotFoundPage } from "@/pages/not-found-page";
import { SchemaPage } from "@/pages/schema-page";
import { StructurePage } from "@/pages/structure-page";
import { TablePage } from "@/pages/table-page";
import { TablesPage } from "@/pages/tables-page";

export function App() {
  return (
    <BrowserRouter>
      <AppProviders>
        <Routes>
          <Route path="/" element={<ConnectPage />} />
          <Route path="/c/:connectionId" element={<AppPage />}>
            <Route index element={<DatabasesPage />} />
            <Route path=":database" element={<DatabasePage />} />
            <Route path=":database/:schema" element={<TablesPage />} />
            <Route path=":database/:schema/schema" caseSensitive element={<SchemaPage />} />
            <Route path=":database/:schema/:table" element={<TablePage />} />
            <Route path=":database/:schema/:table/data" element={<TablePage />} />
            <Route path=":database/:schema/:table/structure" element={<StructurePage />} />
          </Route>
          <Route path="*" element={<NotFoundPage />} />
        </Routes>
      </AppProviders>
    </BrowserRouter>
  );
}
