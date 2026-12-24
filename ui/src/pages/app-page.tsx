import { Outlet, useParams } from "react-router";
import { AppHeader } from "@/ui/organisms/app-header";
import { AppTemplate } from "@/ui/templates/app-template";

export function AppPage() {
  const { connectionId = "", database, schema } = useParams();

  return (
    <AppTemplate
      header={<AppHeader connectionId={connectionId} database={database} schema={schema} />}
      hasNav={database !== undefined}
    >
      <Outlet />
    </AppTemplate>
  );
}
