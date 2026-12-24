import { useTranslation } from "react-i18next";

export function ErrorDetail({ children }: { children?: string | null }) {
  const { t } = useTranslation();
  if (!children) return null;

  return (
    <span className="mt-1.5 block text-xs text-muted">
      {t("app.detail")}
      <span className="mt-0.5 block font-mono wrap-anywhere whitespace-pre-wrap text-fg">{children}</span>
    </span>
  );
}
