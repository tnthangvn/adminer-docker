import { Monitor, Moon, Sun } from "lucide-react";
import { useTranslation } from "react-i18next";
import { ToggleButton } from "@/ui/primitives/toggle-button";

const OPTIONS = [
  { theme: "system", icon: Monitor },
  { theme: "light", icon: Sun },
  { theme: "dark", icon: Moon },
] as const;

type ThemeSwitchProps = { value: string | undefined; onChange: (theme: string) => void };

export function ThemeSwitch({ value, onChange }: ThemeSwitchProps) {
  const { t } = useTranslation();

  return (
    <div
      role="group"
      aria-label={t("app.theme.label")}
      className="flex gap-0.5 rounded-[7px] border border-edge bg-ink p-0.5"
    >
      {OPTIONS.map(({ theme, icon }) => (
        <ToggleButton
          key={theme}
          icon={icon}
          label={t(`app.theme.${theme}`)}
          pressed={value === theme}
          onPress={() => onChange(theme)}
        />
      ))}
    </div>
  );
}
