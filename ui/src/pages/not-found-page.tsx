import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { EmptyState } from "@/ui/molecules/empty-state";

export function NotFoundPage() {
  const { t } = useTranslation();
  return (
    <main className="p-4 tablet:p-5">
      <EmptyState
        title={t("app.notFound")}
        action={
          <Link to="/" className="text-link hover:underline">
            {t("app.goHome")}
          </Link>
        }
      >
        {t("errors.ROUTE.NOT_FOUND")}
      </EmptyState>
    </main>
  );
}
