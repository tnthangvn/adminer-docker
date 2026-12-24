import { useTranslation } from "react-i18next";
import { Input } from "@/ui/primitives/input";

const MAX_HITS = 8;

type TableSearchProps = {
  query: string;
  hits: string[];
  showHits: boolean;
  onQuery: (query: string) => void;
  onPick: (table: string) => void;
};

export function TableSearch({ query, hits, showHits, onQuery, onPick }: TableSearchProps) {
  const { t } = useTranslation();
  const searching = query.trim() !== "";
  const closest = hits.toSorted((a, b) => a.length - b.length).slice(0, MAX_HITS);

  return (
    <div className="relative min-w-0 flex-1 tablet:flex-none">
      <Input
        type="search"
        aria-label={t("schema.find")}
        placeholder={t("schema.find")}
        value={query}
        onChange={(event) => onQuery(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" && searching && closest[0]) onPick(closest[0]);
          if (event.key === "Escape") onQuery("");
        }}
        className={showHits ? "bg-panel tablet:w-[220px] desktop:h-9" : undefined}
      />
      {showHits && searching && (
        <div className="schema-panel absolute inset-x-0 top-full z-10 mt-1 max-h-80 min-w-60 overflow-auto py-1">
          {closest.length === 0 && <p className="px-3 py-2 text-xs text-muted">{t("schema.noMatch")}</p>}
          {closest.map((name) => (
            <button
              key={name}
              type="button"
              onClick={() => onPick(name)}
              className="block min-h-11 w-full truncate px-3 text-left font-mono text-sm text-muted hover:bg-raise hover:text-fg desktop:min-h-7 desktop:text-xs"
            >
              {name}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
