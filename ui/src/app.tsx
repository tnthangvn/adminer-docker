import { BrowserRouter, Route, Routes } from "react-router";
import { AppProviders } from "@/client/providers/app-providers";
import { AppPage } from "@/pages/app-page";
import { ConnectPage } from "@/pages/connect-page";
import { DatabasePage } from "@/pages/database-page";
import { DatabasesPage } from "@/pages/databases-page";
import { NotFoundPage } from "@/pages/not-found-page";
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
          </Route>
          <Route path="*" element={<NotFoundPage />} />
        </Routes>
      </AppProviders>
    </BrowserRouter>
  );
}
