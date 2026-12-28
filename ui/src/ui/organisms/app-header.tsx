import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useMatch, useNavigate, useSearchParams } from "react-router";
import { errorCodeOf } from "@/client/api/error-code";
import { useCloseConnection, useGetConnection } from "@/client/api/generated/connection/connection";
import { System } from "@/client/api/generated/model";
import { useUnsavedChanges } from "@/client/hooks/use-unsaved-changes";
import { endPasswordSession } from "@/client/password-log-in";
import { AppVersion } from "@/ui/organisms/app-version";
import { AccountMenu } from "@/ui/organisms/account-menu";
import { AppNav } from "@/ui/organisms/app-nav";
import { LocationBar } from "@/ui/organisms/location-bar";
import { Preferences } from "@/ui/organisms/preferences";
import { UpdateNotice } from "@/ui/organisms/update-notice";
import { Button } from "@/ui/primitives/button";

type AppHeaderProps = { connectionId: string; database?: string; schema?: string; isRedis: boolean };

export function AppHeader({ connectionId, database, schema, isRedis }: AppHeaderProps) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const { guard } = useUnsavedChanges();
  const { data: connection } = useGetConnection(connectionId);

  const [searchParams] = useSearchParams();
  const isServerSql = useMatch("/sql/:connectionId") !== null;
  const hasDatabases = connection !== undefined && connection.system !== System.sqlite;

  const leave = async () => {
    await endPasswordSession();
    queryClient.clear();
    navigate("/");
  };
  const {
    mutate: close,
    isPending,
    error,
  } = useCloseConnection({
    mutation: {
      onSuccess: leave,
      onError: (failure) => {
        if (errorCodeOf(failure) === "CONNECTION.NOT_FOUND") return leave();
      },
    },
  });
  const logOut = () => guard(() => close({ connectionId }));

  return (
    <header className="shrink-0 border-b border-edge bg-panel">
      <div className="flex h-[52px] items-center gap-2 px-3 tablet:gap-3.5 tablet:px-4 desktop:h-11">
        <LocationBar
          connectionId={connectionId}
          server={connection?.server}
          database={database}
          schema={schema}
          isRedis={isRedis}
          serverSql={isServerSql ? { database: searchParams.get("database") || undefined } : undefined}
        />
        {(database || hasDatabases) && (
          <AppNav
            connectionId={connectionId}
            database={database}
            schema={schema}
            isRedis={isRedis}
            hasDatabases={hasDatabases}
            runsSql={connection?.capabilities?.sql ?? false}
            runsServerSql={connection?.capabilities?.serverSql ?? false}
            isServerSql={isServerSql}
          />
        )}
        <div className="ml-auto hidden shrink-0 items-center gap-3.5 min-[900px]:flex">
          <AppVersion isShort />
          <Preferences />
          <span className="max-w-40 truncate font-mono text-xs text-muted max-desktop:hidden">
            {connection?.username}
          </span>
          <Button variant="link" className="text-muted" disabled={isPending} onClick={logOut}>
            {t("app.logOut")}
          </Button>
        </div>
        <div className="ml-auto min-[900px]:hidden">
          <AccountMenu
            username={connection?.username}
            server={connection?.server}
            loggingOut={isPending}
            onLogOut={logOut}
          />
        </div>
      </div>
      <UpdateNotice className="border-t border-edge" />
      {error && (
        <p role="alert" className="border-t border-edge px-4 py-2 text-bin">
          {t("app.logOutFailed")}
        </p>
      )}
    </header>
  );
}
