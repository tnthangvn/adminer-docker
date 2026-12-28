import { useTranslation } from "react-i18next";

export function UnknownValue() {
  const { t } = useTranslation();
  return (
    <span className="text-muted">
      <span aria-hidden>–</span>
      <span className="sr-only">{t("browse.tables.unknown")}</span>
    </span>
  );
}
