import { LoaderCircle } from "lucide-react";
import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import { useGetHealth } from "@/client/api/generated/setting/setting";
import { StatusMessage } from "@/ui/molecules/status-message";
import { Button } from "@/ui/primitives/button";

export function AppStatus() {
  const { t } = useTranslation();
  const { data, error, isFetching, refetch } = useGetHealth();

  if (error) {
    const code = errorCodeOf(error);

    if (code === "AUTH.TOKEN_REQUIRED") {
      return (
        <div role="alert">
          <StatusMessage title={t("app.accessNeeded")}>{t(`errors.${code}`)}</StatusMessage>
        </div>
      );
    }

    return (
      <div role="alert">
        <StatusMessage
          title={t("app.loadFailed")}
          action={
            <Button disabled={isFetching} onClick={() => refetch()}>
              {t("app.retry")}
            </Button>
          }
        >
          {code ? t(`errors.${code}`) : t("app.unreachable")}
        </StatusMessage>
      </div>
    );
  }

  if (!data) {
    return (
      <p role="status" className="flex items-center gap-2 text-muted">
        <LoaderCircle aria-hidden className="size-4 motion-safe:animate-spin" />
        {t("app.loading")}
      </p>
    );
  }

  return <StatusMessage title={t("app.running")}>{t("app.version", { version: data.version })}</StatusMessage>;
}
