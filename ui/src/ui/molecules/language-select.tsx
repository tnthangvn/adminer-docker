import { Languages } from "lucide-react";
import { useTranslation } from "react-i18next";
import { SearchSelect } from "@/ui/molecules/search-select";

type LanguageSelectProps<Value extends string> = {
  value: Value;
  options: readonly { value: Value; name: string }[];
  onChange: (value: Value) => void;
};

export function LanguageSelect<Value extends string>({ value, options, onChange }: LanguageSelectProps<Value>) {
  const { t } = useTranslation();
  const selected = options.find((option) => option.value === value);

  return (
    <SearchSelect
      aria-label={t("app.language")}
      value={value}
      options={options.map(({ value: language, name }) => ({ value: language, label: name, lang: language }))}
      onChange={onChange}
      className="w-auto min-w-11 justify-center gap-1.5 border-transparent bg-transparent px-0 text-xs text-muted hover:text-fg tablet:text-xs desktop:h-[30px] desktop:text-xs"
    >
      <Languages aria-hidden className="size-4 desktop:size-3.5" />
      <span className="uppercase tablet:hidden">{value}</span>
      <span lang={value} className="hidden tablet:inline">
        {selected?.name}
      </span>
    </SearchSelect>
  );
}
