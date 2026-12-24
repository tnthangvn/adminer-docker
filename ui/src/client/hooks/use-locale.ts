import { useTranslation } from "react-i18next";
import { changeLocale, type Locale } from "@/client/i18n";

export function useLocale() {
  const { i18n } = useTranslation();
  return { locale: i18n.language as Locale, changeLocale };
}
