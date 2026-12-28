import { Fragment, useCallback, useDeferredValue, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useSearchParams } from "react-router";
import type { Table as TableInfo } from "@/client/api/generated/model";
import { formatBytes, formatNumber } from "@/client/format";
import { useHasSchemas } from "@/client/hooks/use-has-schemas";
import { useLocale } from "@/client/hooks/use-locale";
import { usePlaceName } from "@/client/hooks/use-place-name";
import { schemaPath, tablePath } from "@/client/paths";
import type { SchemaGraph } from "@/client/schema-layout/model";
import { groupTableList, readGroupsShown, writeGroupsShown } from "@/client/table-groups";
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
import { SchemaTools } from "@/ui/organisms/alter/schema-tools";
import { GroupList } from "@/ui/organisms/group-list";
import { TableActions } from "@/ui/organisms/table-actions";
import { CELL, ROW } from "@/ui/organisms/table-list-row";
import { TableListRows } from "@/ui/organisms/table-list-rows";
import { MIN_SEARCH_LENGTH, TextMatchList, TextSearchForm } from "@/ui/organisms/text-search";
import { Button } from "@/ui/primitives/button";
import { Checkbox } from "@/ui/primitives/checkbox";
import { Input } from "@/ui/primitives/input";
import { Skeleton } from "@/ui/primitives/skeleton";
import { Cell, HeaderCell, RowHeaderCell, Table } from "@/ui/primitives/table";
import { cn } from "@/ui/utils";

const COLUMNS = [
  { key: "name", label: "name", className: "" },
  { key: "rowEstimate", label: "rows", className: "w-[120px] max-tablet:hidden" },
  { key: "dataBytes", label: "data", className: "w-[100px] max-tablet:hidden" },
  { key: "indexBytes", label: "indexes", className: "w-[100px] max-tablet:hidden" },
  { key: "totalBytes", label: "total", className: "w-[180px] tablet:*:pr-5 desktop:w-[30%]" },
] as const satisfies { key: TableSortKey; label: string; className: string }[];

const SKELETON_ROWS = 12;

export type SchemaAddress = { connectionId: string; database: string; schema: string };

type TableListViewProps = {
  address?: SchemaAddress;
  tables?: TableInfo[];
  graph?: SchemaGraph;
  hasNoGraph?: boolean;
};

export function TableListView({ address, tables, graph, hasNoGraph = false }: TableListViewProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const hasSchemas = useHasSchemas(address?.connectionId);
  const placeName = usePlaceName(address);
  const [scrollElement, setScrollElement] = useState<HTMLDivElement | null>(null);
  const [filter, setFilter] = useState("");
  const [sort, setSort] = useState(DEFAULT_TABLE_SORT);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [searchParams, setSearchParams] = useSearchParams();
  const searchedText = searchParams.get("search")?.trim() ?? "";
  const isSearching = searchedText.length >= MIN_SEARCH_LENGTH;
  const deferredFilter = useDeferredValue(filter);
  const summary = useMemo(() => summarizeTables(tables ?? []), [tables]);
  const sorted = useMemo(() => sortTables(tables ?? [], sort), [tables, sort]);
  const schema = address?.schema;
  const [isGroupsShown, setIsGroupsShown] = useState(readGroupsShown);
  const grouping = useMemo(
    () => (schema !== undefined && tables && graph ? groupTableList(tables, graph, schema) : undefined),
    [schema, tables, graph],
  );
  const canGroup = !hasNoGraph && tables?.length !== 0 && (!grouping || grouping.groups.length > 1);
  const isGrouped = canGroup && isGroupsShown;
  const pickedGroup = searchParams.get("group");
  const group = isGrouped ? (grouping?.groups.find(({ key }) => key === pickedGroup)?.key ?? null) : null;
  const shown = useMemo(
    () =>
      sorted.filter(
        ({ name }) =>
          matchesName(name, deferredFilter) && (group === null || grouping?.groupOf.get(name)?.key === group),
      ),
    [sorted, deferredFilter, group, grouping],
  );

  const chosen = useMemo(() => sorted.filter(({ name }) => selected.has(name)), [sorted, selected]);
  const chosenShown = shown.filter(({ name }) => selected.has(name)).length;
  const select = useCallback(
    (name: string) =>
      setSelected((names) => {
        const next = new Set(names);
        if (!next.delete(name)) next.add(name);
        return next;
      }),
    [],
  );
  const selectShown = (isChecked: boolean) => {
    const next = new Set(selected);
    for (const { name } of shown) {
      if (isChecked) next.add(name);
      else next.delete(name);
    }
    setSelected(next);
  };
  const pathOf = (table: string) => (address ? tablePath({ ...address, table }) : "");

  const summaryText = [
    t("browse.tables.count", { count: summary.tables, value: formatNumber(summary.tables, locale) }),
    summary.views > 0 && t("browse.tables.views", { count: summary.views, value: formatNumber(summary.views, locale) }),
    formatBytes(summary.totalBytes, locale),
  ].filter(Boolean);

  const pickGroup = (key: string | null) => setSearchParams(key === null ? {} : { group: key });
  const toggleGroups = () => {
    setIsGroupsShown(!isGroupsShown);
    writeGroupsShown(!isGroupsShown);
  };

  return (
    <div className="flex min-h-0 flex-1 max-desktop:flex-col">
      {isGrouped && (
        <GroupList
          allLabel={t("browse.groups.all")}
          otherLabel={t("schema.unlinked")}
          hint={
            address && (
              <>
                {t("browse.groups.hint")}{" "}
                <Link
                  to={schemaPath(address.connectionId, address.database, address.schema)}
                  className="text-link hover:underline"
                >
                  {t("browse.groups.openDiagram")}
                </Link>
              </>
            )
          }
          groups={grouping?.groups}
          total={tables?.length ?? 0}
          current={group}
          onPick={pickGroup}
        />
      )}
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <div className="flex min-h-[54px] shrink-0 flex-wrap items-center gap-x-4 gap-y-1 px-4 pt-2 max-desktop:pb-3 tablet:px-5 tablet:pt-3">
          <h1 className="max-w-full truncate text-lg font-semibold">{placeName ?? <Skeleton className="w-24" />}</h1>
          <p className="text-muted">{tables ? summaryText.join(", ") : <Skeleton className="w-32" />}</p>
          <div className="ml-auto flex items-center gap-3">
            {canGroup && (
              <Button variant="link" disabled={!grouping} onClick={toggleGroups}>
                {t(isGroupsShown ? "browse.groups.hide" : "browse.groups.show")}
              </Button>
            )}
            {address && <SchemaTools address={address} />}
          </div>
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
          <TextSearchForm
            key={searchedText}
            text={searchedText}
            isDisabled={!tables?.length}
            onSearch={(search) => setSearchParams({ search })}
          />
          <p className="text-xs text-muted">{t("browse.tables.estimate")}</p>
        </div>
        <div ref={setScrollElement} className="min-h-0 flex-1 overflow-auto border-t border-edge">
          {address && isSearching ? (
            <TextMatchList address={address} text={searchedText} onClose={() => setSearchParams({})} />
          ) : tables?.length === 0 ? (
            <div className="p-4 tablet:p-5">
              {hasSchemas ? (
                <EmptyState title={t("browse.tables.empty")}>{t("browse.tables.emptyHint")}</EmptyState>
              ) : (
                <EmptyState title={t("alter.emptyDatabase")}>{t("alter.emptyDatabaseHint")}</EmptyState>
              )}
            </div>
          ) : tables && shown.length === 0 ? (
            <div className="p-4 tablet:p-5">
              <EmptyState
                title={t("browse.tables.noMatch")}
                action={
                  <Button
                    onClick={() => {
                      setFilter("");
                      pickGroup(null);
                    }}
                  >
                    {t("browse.clearFilter")}
                  </Button>
                }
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
                <tr className="max-tablet:flex max-tablet:h-11 max-tablet:items-center max-tablet:border-b max-tablet:border-edge max-tablet:pr-1 max-tablet:pl-4">
                  <HeaderCell className="max-tablet:static max-tablet:h-auto max-tablet:border-0 max-tablet:p-0 tablet:w-[46px] tablet:pr-0 tablet:pl-5">
                    <Checkbox
                      aria-label={t("browse.tables.selectAll")}
                      disabled={!shown.length}
                      checked={chosenShown > 0 && chosenShown === shown.length}
                      isMixed={chosenShown > 0 && chosenShown < shown.length}
                      onChange={(event) => selectShown(event.target.checked)}
                    />
                  </HeaderCell>
                  {COLUMNS.map(({ key, label, className }) => (
                    <Fragment key={key}>
                      <SortHeader
                        label={t(`browse.tables.${label}`)}
                        direction={sort.key === key ? (sort.descending ? "descending" : "ascending") : undefined}
                        alignEnd={key !== "name" && key !== "totalBytes"}
                        onSort={() => setSort(nextTableSort(sort, key))}
                        className={cn(
                          "max-tablet:static max-tablet:h-full max-tablet:w-auto max-tablet:border-0 max-tablet:text-[13px] max-tablet:last:ml-auto",
                          className,
                        )}
                      />
                      {key === "name" && isGrouped && (
                        <HeaderCell className="w-[18%] max-desktop:hidden">{t("browse.groups.column")}</HeaderCell>
                      )}
                    </Fragment>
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
                    selected={selected}
                    groupOf={isGrouped ? grouping?.groupOf : undefined}
                    pathOf={pathOf}
                    onSelect={select}
                    scrollElement={scrollElement}
                  />
                ) : (
                  Array.from({ length: SKELETON_ROWS }, (_, index) => <SkeletonRow key={index} isGrouped={isGrouped} />)
                )}
              </tbody>
            </Table>
          )}
        </div>
        {address && !isSearching && (
          <TableActions address={address} tables={chosen} onClear={() => setSelected(new Set())} />
        )}
      </div>
    </div>
  );
}

function SkeletonRow({ isGrouped }: { isGrouped: boolean }) {
  return (
    <tr className={ROW}>
      <Cell className={cn(CELL, "max-tablet:row-span-2")} />
      <RowHeaderCell className={CELL}>
        <Skeleton className="w-40" />
      </RowHeaderCell>
      {isGrouped && (
        <Cell className="max-desktop:hidden">
          <Skeleton className="w-20" />
        </Cell>
      )}
      <Cell className={cn(CELL, "max-tablet:col-span-2 max-tablet:col-start-2 max-tablet:row-start-2 max-tablet:pt-2")}>
        <Skeleton className="w-14 tablet:ml-auto" />
      </Cell>
      <Cell className="max-tablet:hidden">
        <Skeleton className="ml-auto w-12" />
      </Cell>
      <Cell className="max-tablet:hidden">
        <Skeleton className="ml-auto w-12" />
      </Cell>
      <Cell className={cn(CELL, "max-tablet:col-start-3 max-tablet:row-start-1 tablet:pr-5")}>
        <Skeleton className="w-14 tablet:w-full" />
      </Cell>
    </tr>
  );
}
