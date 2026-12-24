import { useTranslation } from "react-i18next";
import { useLocation } from "react-router";
import { useGetHealth } from "@/client/api/generated/setting/setting";
import type { ConnectState } from "@/client/providers/app-providers";
import { ConnectionForm } from "@/ui/organisms/connection-form";
import { Preferences } from "@/ui/organisms/preferences";
import { RequestError } from "@/ui/organisms/request-error";
import { ConnectTemplate } from "@/ui/templates/connect-template";

export function ConnectPage() {
  const { t } = useTranslation();
  const { error, isFetching, refetch } = useGetHealth({ query: { staleTime: Infinity } });

  const state = useLocation().state as ConnectState;

  return (
    <ConnectTemplate title={t("connect.title")} footer={<Preferences />}>
      {error ? (
        <RequestError error={error} title={t("app.loadFailed")} retrying={isFetching} onRetry={() => refetch()} />
      ) : (
        <>
          {state?.connectionEnded && (
            <p role="status" className="mb-4">
              {t("errors.CONNECTION.NOT_FOUND")}
            </p>
          )}
          <ConnectionForm />
        </>
      )}
    </ConnectTemplate>
  );
}
