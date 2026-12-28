import { useId } from "react";
import { useTranslation } from "react-i18next";
import { SearchSelect } from "@/ui/molecules/search-select";

type RunPlaceProps = {
  chosen?: string;
  standard: string;
  runsOn?: string;
  hint?: string;
  databases: string[];
  isDisabled: boolean;
  onChoose: (database: string | undefined) => void;
};

export function RunPlace({ chosen, standard, runsOn, hint, databases, isDisabled, onChoose }: RunPlaceProps) {
  const { t } = useTranslation();
  const id = useId();
  const names = chosen === undefined || databases.includes(chosen) ? databases : [chosen, ...databases];

  return (
    <div className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1.5 border-b border-edge bg-panel px-4 py-2 text-xs">
      <label htmlFor={id} className="text-muted">
        {t("query.place.database")}
      </label>
      <div className="w-[260px] max-w-full max-tablet:min-w-0 max-tablet:flex-1">
        <SearchSelect
          id={id}
          disabled={isDisabled}
          value={chosen ?? ""}
          options={[{ value: "", label: standard }, ...names.map((name) => ({ value: name, label: name }))]}
          onChange={(name) => onChoose(name || undefined)}
          className="desktop:h-[30px] desktop:text-xs"
        />
      </div>
      <p role="status" className="min-w-0 wrap-anywhere text-muted max-tablet:basis-full">
        {runsOn === undefined ? hint : <RunsOn name={runsOn} />}
      </p>
    </div>
  );
}

function RunsOn({ name }: { name: string }) {
  const { t } = useTranslation();
  return <span className="text-fg">{t("query.place.runsOn", { name })}</span>;
}
