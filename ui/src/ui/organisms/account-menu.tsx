import { useTheme } from "next-themes";
import { Settings2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useAppVersion } from "@/client/hooks/use-app-version";
import { useLocale } from "@/client/hooks/use-locale";
import { LOCALES } from "@/client/i18n";
import { AppVersion } from "@/ui/organisms/app-version";
import { LANGUAGES } from "@/ui/organisms/preferences";
import { Menu, MenuItem, MenuLabel, MenuRadioGroup, MenuRadioItem, MenuSeparator } from "@/ui/primitives/menu";

type AccountMenuProps = { username?: string; server?: string; loggingOut: boolean; onLogOut: () => void };

export function AccountMenu({ username, server, loggingOut, onLogOut }: AccountMenuProps) {
  const { t } = useTranslation();
  const { theme, setTheme } = useTheme();
  const { locale, changeLocale } = useLocale();
  const { version } = useAppVersion();

  return (
    <Menu
      align="end"
      trigger={
        <button
          type="button"
          aria-label={t("app.account")}
          className="flex size-11 shrink-0 items-center justify-center rounded-[5px] text-muted hover:text-fg"
        >
          <Settings2 aria-hidden className="size-5" />
        </button>
      }
    >
      {username && (
        <MenuLabel className="font-mono wrap-anywhere">
          {username}
          <br />
          {server}
        </MenuLabel>
      )}
      <MenuSeparator />
      <MenuLabel>{t("app.theme.label")}</MenuLabel>
      <MenuRadioGroup value={theme} onValueChange={setTheme}>
        {(["system", "light", "dark"] as const).map((option) => (
          <MenuRadioItem key={option} value={option}>
            {t(`app.theme.${option}`)}
          </MenuRadioItem>
        ))}
      </MenuRadioGroup>
      <MenuSeparator />
      <MenuLabel>{t("app.language")}</MenuLabel>
      <MenuRadioGroup
        value={locale}
        onValueChange={(value) => {
          const next = LOCALES.find((option) => option === value);
          if (next) void changeLocale(next);
        }}
      >
        {LANGUAGES.map(({ value, name }) => (
          <MenuRadioItem key={value} value={value} lang={value}>
            {name}
          </MenuRadioItem>
        ))}
      </MenuRadioGroup>
      <MenuSeparator />
      <MenuItem disabled={loggingOut} onSelect={onLogOut}>
        {t("app.logOut")}
      </MenuItem>
      {version && (
        <>
          <MenuSeparator />
          <MenuLabel>
            <AppVersion />
          </MenuLabel>
        </>
      )}
    </Menu>
  );
}
