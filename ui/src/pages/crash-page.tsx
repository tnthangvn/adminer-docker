import { useTranslation } from "react-i18next";
import { ErrorState } from "@/ui/molecules/error-state";

export function CrashPage() {
  const { t } = useTranslation();
  return (
    <main className="p-4 tablet:p-5">
      <ErrorState title={t("app.loadFailed")} onRetry={() => location.reload()}>
        {t("errors.INTERNAL.UNEXPECTED")}
      </ErrorState>
    </main>
  );
}
