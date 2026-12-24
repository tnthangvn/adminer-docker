import { AppHeader } from "@/ui/organisms/app-header";
import { AppStatus } from "@/ui/organisms/app-status";
import { AppTemplate } from "@/ui/templates/app-template";

export function HomePage() {
  return (
    <AppTemplate header={<AppHeader />}>
      <AppStatus />
    </AppTemplate>
  );
}
