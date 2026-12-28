import { Suspense } from "react";
import { useTranslation } from "react-i18next";
import { Navigate, Outlet, useMatch, useParams } from "react-router";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { servesKeys } from "@/client/api/redis";
import { useRememberDatabase } from "@/client/hooks/use-remember-database";
import { databasesPath, redisDatabasesPath } from "@/client/paths";
import { AppHeader } from "@/ui/organisms/app-header";
import { SessionGate } from "@/ui/organisms/session-gate";
import { Skeleton } from "@/ui/primitives/skeleton";
import { AppTemplate } from "@/ui/templates/app-template";

export function AppPage() {
  const { connectionId = "", database, schema } = useParams();
  const isRedis = useMatch("/r/*") !== null;
  const { data: connection } = useGetConnection(connectionId);
  const hasKeys = servesKeys(connection);
  useRememberDatabase(connection, database);

  if (hasKeys !== undefined && hasKeys !== isRedis) {
    return <Navigate replace to={hasKeys ? redisDatabasesPath(connectionId) : databasesPath(connectionId)} />;
  }

  return (
    <AppTemplate
      header={<AppHeader connectionId={connectionId} database={database} schema={schema} isRedis={isRedis} />}
      hasNav={database !== undefined}
    >
      <Suspense fallback={<PageLoading />}>
        <Outlet />
      </Suspense>
      <SessionGate connectionId={connectionId} />
    </AppTemplate>
  );
}

function PageLoading() {
  const { t } = useTranslation();
  return (
    <div role="status" aria-label={t("app.loading")} className="flex flex-1 flex-col gap-5 p-4 tablet:p-5">
      <Skeleton className="h-4 w-48" />
      <Skeleton className="w-full" />
      <Skeleton className="w-full" />
    </div>
  );
}
