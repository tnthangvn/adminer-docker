import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import { errorCodeOf } from "@/client/api/error-code";
import { useCloseConnection, useGetConnection } from "@/client/api/generated/connection/connection";
import { AccountMenu } from "@/ui/organisms/account-menu";
import { AppNav } from "@/ui/organisms/app-nav";
import { LocationBar } from "@/ui/organisms/location-bar";
import { Preferences } from "@/ui/organisms/preferences";
import { Button } from "@/ui/primitives/button";

type AppHeaderProps = { connectionId: string; database?: string; schema?: string };

export function AppHeader({ connectionId, database, schema }: AppHeaderProps) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const { data: connection } = useGetConnection(connectionId);

  const leave = () => {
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
        if (errorCodeOf(failure) === "CONNECTION.NOT_FOUND") leave();
      },
    },
  });
  const logOut = () => close({ connectionId });

  return (
    <header className="shrink-0 border-b border-edge bg-panel">
      <div className="flex h-[52px] items-center gap-2 px-3 tablet:gap-3.5 tablet:px-4 desktop:h-11">
        <LocationBar connectionId={connectionId} server={connection?.server} database={database} schema={schema} />
        {database && <AppNav connectionId={connectionId} database={database} schema={schema} />}
        <div className="ml-auto hidden shrink-0 items-center gap-3.5 tablet:flex">
          <Preferences />
          <span className="max-w-40 truncate font-mono text-xs text-muted max-desktop:hidden">
            {connection?.username}
          </span>
          <Button variant="link" className="text-muted" disabled={isPending} onClick={logOut}>
            {t("app.logOut")}
          </Button>
        </div>
        <div className="ml-auto tablet:hidden">
          <AccountMenu
            username={connection?.username}
            server={connection?.server}
            loggingOut={isPending}
            onLogOut={logOut}
          />
        </div>
      </div>
      {error && (
        <p role="alert" className="border-t border-edge px-4 py-2 text-bin">
          {t("app.logOutFailed")}
        </p>
      )}
    </header>
  );
}
