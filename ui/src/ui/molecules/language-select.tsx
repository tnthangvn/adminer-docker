import { Languages } from "lucide-react";
import { useTranslation } from "react-i18next";

type LanguageSelectProps<Value extends string> = {
  value: Value;
  options: readonly { value: Value; name: string }[];
  onChange: (value: Value) => void;
};

export function LanguageSelect<Value extends string>({ value, options, onChange }: LanguageSelectProps<Value>) {
  const { t } = useTranslation();
  const selected = options.find((option) => option.value === value);

  return (
    <div className="relative flex h-11 min-w-11 items-center justify-center gap-1.5 rounded-[5px] text-xs text-muted hover:text-fg has-focus-visible:outline-2 has-focus-visible:outline-offset-1 has-focus-visible:outline-amber tablet:h-10 desktop:h-[30px]">
      <Languages aria-hidden className="size-4 desktop:size-3.5" />
      <span aria-hidden className="uppercase tablet:hidden">
        {value}
      </span>
      <span aria-hidden className="hidden tablet:inline">
        {selected?.name}
      </span>
      <select
        aria-label={t("app.language")}
        value={value}
        onChange={(event) => {
          const next = options.find((option) => option.value === event.target.value);
          if (next) onChange(next.value);
        }}
        className="absolute inset-0 bg-panel text-base text-fg opacity-0 desktop:text-xs"
      >
        {options.map((option) => (
          <option key={option.value} value={option.value} lang={option.value}>
            {option.name}
          </option>
        ))}
      </select>
    </div>
  );
}
