import { useTheme } from "next-themes";
import { useTranslation } from "react-i18next";
import { useLocale } from "@/client/hooks/use-locale";
import { LanguageSelect } from "@/ui/molecules/language-select";
import { ThemeSwitch } from "@/ui/molecules/theme-switch";

const LANGUAGES = [
  { value: "en", name: "English" },
  { value: "vi", name: "Tiếng Việt" },
] as const;

export function AppHeader() {
  const { t } = useTranslation();
  const { theme, setTheme } = useTheme();
  const { locale, changeLocale } = useLocale();

  return (
    <header className="flex h-[60px] shrink-0 items-center gap-2 border-b border-edge bg-panel px-3 tablet:gap-3.5 tablet:px-4 desktop:h-11">
      <span className="min-w-0 flex-1 truncate font-medium">{t("app.name")}</span>
      <LanguageSelect value={locale} options={LANGUAGES} onChange={changeLocale} />
      <ThemeSwitch value={theme} onChange={setTheme} />
    </header>
  );
}
