import { X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import type { TableGroup } from "@/client/schema-layout/groups";
import type { SchemaModel } from "@/client/schema-layout/model";
import { TableSearch } from "@/ui/organisms/schema-canvas/table-search";

const ITEM =
  "flex min-h-11 w-full items-center gap-2 px-4 text-left hover:bg-raise hover:text-fg max-tablet:text-sm desktop:min-h-6 desktop:text-xs";

type TableDirectoryProps = {
  model: SchemaModel;
  groups: TableGroup[];
  query: string;
  hits: Set<string>;
  selected: string | null;
  onQuery: (query: string) => void;
  onPickTable: (table: string) => void;
  onPickGroup: (key: string) => void;
  onClose: () => void;
};

export function TableDirectory({
  model,
  groups,
  query,
  hits,
  selected,
  onQuery,
  onPickTable,
  onPickGroup,
  onClose,
}: TableDirectoryProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const shown = groups
    .map((group) => ({ ...group, tables: group.tables.filter((name) => hits.has(name)).toSorted() }))
    .filter((group) => group.tables.length > 0);

  return (
    <aside
      aria-label={t("schema.tableList")}
      className="flex min-h-0 w-[264px] shrink-0 flex-col border-r border-edge bg-panel max-tablet:absolute max-tablet:inset-0 max-tablet:z-20 max-tablet:w-full max-tablet:border-r-0"
    >
      <div className="flex items-center gap-1 border-b border-edge py-2.5 pr-2 pl-4 [&>div]:flex-1">
        <TableSearch query={query} hits={[...hits]} showHits={false} onQuery={onQuery} onPick={onPickTable} />
        <button
          type="button"
          aria-label={t("schema.closeTableList")}
          title={t("schema.closeTableList")}
          onClick={onClose}
          className="flex size-11 shrink-0 items-center justify-center rounded-[5px] text-muted hover:bg-raise hover:text-fg desktop:size-8"
        >
          <X aria-hidden className="size-4" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto pb-4 [scrollbar-width:thin]">
        {shown.length === 0 && <p className="px-4 py-3 text-muted">{t("schema.noMatch")}</p>}
        {shown.map((group) => (
          <section key={group.key} className="mt-2 [contain-intrinsic-height:auto_300px] [content-visibility:auto]">
            <h3 className="font-semibold">
              <button type="button" onClick={() => onPickGroup(group.key)} className={ITEM}>
                <span className="truncate">{group.name ?? t("schema.unlinked")}</span>
                <span className="ml-auto font-normal text-muted">{formatNumber(group.tables.length, locale)}</span>
              </button>
            </h3>
            <ul>
              {group.tables.map((name) => {
                const table = model.tables.get(name)!;
                const links = table.outgoing.length + table.incoming.length;
                return (
                  <li key={name}>
                    <button
                      type="button"
                      aria-current={name === selected || undefined}
                      onClick={() => onPickTable(name)}
                      className={`${ITEM} font-mono text-muted aria-[current]:bg-sel aria-[current]:text-here`}
                    >
                      <span className="truncate">{name}</span>
                      <span className="sr-only">
                        {t("schema.links", { count: links, value: formatNumber(links, locale) })}
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </section>
        ))}
      </div>
    </aside>
  );
}
