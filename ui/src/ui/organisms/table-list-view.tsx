import { useDeferredValue, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Table as TableInfo } from "@/client/api/generated/model";
import { formatBytes, formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import {
  DEFAULT_TABLE_SORT,
  matchesName,
  nextTableSort,
  sortTables,
  summarizeTables,
  type TableSortKey,
} from "@/client/table-list";
import { EmptyState } from "@/ui/molecules/empty-state";
import { SortHeader } from "@/ui/molecules/sort-header";
import { CELL, ROW } from "@/ui/organisms/table-list-row";
import { TableListRows } from "@/ui/organisms/table-list-rows";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";
import { Skeleton } from "@/ui/primitives/skeleton";
import { Cell, RowHeaderCell, Table } from "@/ui/primitives/table";
import { cn } from "@/ui/utils";

const COLUMNS = [
  { key: "name", label: "name", className: "tablet:*:pl-5" },
  { key: "rowEstimate", label: "rows", className: "w-[120px] max-tablet:hidden" },
  { key: "dataBytes", label: "data", className: "w-[100px] max-tablet:hidden" },
  { key: "indexBytes", label: "indexes", className: "w-[100px] max-tablet:hidden" },
  { key: "totalBytes", label: "total", className: "w-[180px] tablet:*:pr-5 desktop:w-[30%]" },
] as const satisfies { key: TableSortKey; label: string; className: string }[];

const SKELETON_ROWS = 12;

export function TableListView({ schema, tables }: { schema?: string; tables?: TableInfo[] }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const [scrollElement, setScrollElement] = useState<HTMLDivElement | null>(null);
  const [filter, setFilter] = useState("");
  const [sort, setSort] = useState(DEFAULT_TABLE_SORT);
  const deferredFilter = useDeferredValue(filter);
  const summary = useMemo(() => summarizeTables(tables ?? []), [tables]);
  const sorted = useMemo(() => sortTables(tables ?? [], sort), [tables, sort]);
  const shown = useMemo(() => sorted.filter(({ name }) => matchesName(name, deferredFilter)), [sorted, deferredFilter]);

  const summaryText = [
    t("browse.tables.count", { count: summary.tables, value: formatNumber(summary.tables, locale) }),
    summary.views > 0 && t("browse.tables.views", { count: summary.views, value: formatNumber(summary.views, locale) }),
    formatBytes(summary.totalBytes, locale),
  ].filter(Boolean);

  return (
    <>
      <div className="flex min-h-[54px] shrink-0 flex-wrap items-center gap-x-4 gap-y-1 px-4 pt-2 tablet:px-5 tablet:pt-3">
        <h1 className="max-w-full truncate text-lg font-semibold">{schema ?? <Skeleton className="w-24" />}</h1>
        <p className="text-muted">{tables ? summaryText.join(", ") : <Skeleton className="w-32" />}</p>
      </div>
      <div className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-1.5 px-4 pb-3 tablet:px-5">
        <Input
          type="search"
          aria-label={t("browse.tables.filter")}
          placeholder={t("browse.tables.filter")}
          value={filter}
          disabled={!tables?.length}
          onChange={(event) => setFilter(event.target.value)}
          className="tablet:w-[280px]"
        />
        <p className="text-xs text-muted">{t("browse.tables.estimate")}</p>
      </div>
      <div ref={setScrollElement} className="min-h-0 flex-1 overflow-auto border-t border-edge">
        {tables?.length === 0 ? (
          <div className="p-4 tablet:p-5">
            <EmptyState title={t("browse.tables.empty")}>{t("browse.tables.emptyHint")}</EmptyState>
          </div>
        ) : tables && shown.length === 0 ? (
          <div className="p-4 tablet:p-5">
            <EmptyState
              title={t("browse.tables.noMatch")}
              action={<Button onClick={() => setFilter("")}>{t("browse.clearFilter")}</Button>}
            >
              {t("browse.noMatchHint")}
            </EmptyState>
          </div>
        ) : (
          <Table
            aria-label={t("browse.tables.title")}
            aria-busy={!tables}
            aria-rowcount={tables && shown.length + 1}
            className="max-tablet:block"
          >
            <thead className="max-tablet:sticky max-tablet:top-0 max-tablet:z-1 max-tablet:block max-tablet:bg-panel">
              <tr className="max-tablet:flex max-tablet:h-11 max-tablet:justify-between max-tablet:border-b max-tablet:border-edge max-tablet:px-1">
                {COLUMNS.map(({ key, label, className }) => (
                  <SortHeader
                    key={key}
                    label={t(`browse.tables.${label}`)}
                    direction={sort.key === key ? (sort.descending ? "descending" : "ascending") : undefined}
                    alignEnd={key !== "name" && key !== "totalBytes"}
                    onSort={() => setSort(nextTableSort(sort, key))}
                    className={cn(
                      "max-tablet:static max-tablet:h-full max-tablet:w-auto max-tablet:border-0 max-tablet:text-[13px]",
                      className,
                    )}
                  />
                ))}
              </tr>
            </thead>
            <tbody className="max-tablet:block">
              {tables ? (
                <TableListRows
                  tables={shown}
                  largestBytes={summary.largestBytes}
                  locale={locale}
                  t={t}
                  scrollElement={scrollElement}
                />
              ) : (
                Array.from({ length: SKELETON_ROWS }, (_, index) => <SkeletonRow key={index} />)
              )}
            </tbody>
          </Table>
        )}
      </div>
    </>
  );
}

function SkeletonRow() {
  return (
    <tr className={ROW}>
      <RowHeaderCell className={cn(CELL, "tablet:pl-5")}>
        <Skeleton className="w-40" />
      </RowHeaderCell>
      <Cell className={cn(CELL, "max-tablet:col-span-2 max-tablet:row-start-2 max-tablet:pt-2")}>
        <Skeleton className="w-14 tablet:ml-auto" />
      </Cell>
      <Cell className="max-tablet:hidden">
        <Skeleton className="ml-auto w-12" />
      </Cell>
      <Cell className="max-tablet:hidden">
        <Skeleton className="ml-auto w-12" />
      </Cell>
      <Cell className={cn(CELL, "max-tablet:col-start-2 max-tablet:row-start-1 tablet:pr-5")}>
        <Skeleton className="w-14 tablet:w-full" />
      </Cell>
    </tr>
  );
}
