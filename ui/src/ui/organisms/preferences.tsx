import { useTheme } from "next-themes";
import { useLocale } from "@/client/hooks/use-locale";
import { LanguageSelect } from "@/ui/molecules/language-select";
import { ThemeSwitch } from "@/ui/molecules/theme-switch";

export const LANGUAGES = [
  { value: "en", name: "English" },
  { value: "vi", name: "Tiếng Việt" },
] as const;

export function Preferences() {
  const { theme, setTheme } = useTheme();
  const { locale, changeLocale } = useLocale();

  return (
    <>
      <LanguageSelect value={locale} options={LANGUAGES} onChange={changeLocale} />
      <ThemeSwitch value={theme} onChange={setTheme} />
    </>
  );
}
