import { useEffect, useRef, type ComponentProps } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { formatBytes } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import type { TableSort } from "@/client/table-list";
import { SizeBar } from "@/ui/molecules/size-bar";
import { SortHeader } from "@/ui/molecules/sort-header";
import { UnknownValue } from "@/ui/molecules/unknown-value";
import { CELL, SELECTED } from "@/ui/organisms/table-list-row";
import { Checkbox } from "@/ui/primitives/checkbox";
import { Skeleton } from "@/ui/primitives/skeleton";
import { Cell, HeaderCell, RowHeaderCell, Table } from "@/ui/primitives/table";
import { cn } from "@/ui/utils";

const ROW =
  "group relative max-tablet:flex max-tablet:min-h-12 max-tablet:items-center max-tablet:gap-4 max-tablet:border-b max-tablet:border-rule max-tablet:px-4 max-tablet:py-2";
const HEADER = "max-tablet:static max-tablet:h-full max-tablet:w-auto max-tablet:border-0 max-tablet:text-[13px]";
const COLUMNS = [
  { key: "name", label: "name", className: "" },
  { key: "totalBytes", label: "size", className: "max-tablet:ml-auto tablet:w-[180px] tablet:*:pr-5 desktop:w-[30%]" },
] as const;
const CHECK = "tablet:w-[46px] tablet:pr-0 tablet:pl-5";
const SKELETON_ROWS = 12;

type DatabaseTableProps = {
  rows?: { name: string; totalBytes?: number | null; isProtected: boolean }[];
  created?: string;
  selection?: {
    selected: ReadonlySet<string>;
    allShown: ComponentProps<typeof Checkbox>;
    toggle: (name: string) => void;
  };
  sort: TableSort;
  hasSizes: boolean;
  isMeasuring: boolean;
  largestBytes: number;
  pathOf: (name: string) => string;
  onSort: (key: TableSort["key"]) => void;
};

export function DatabaseTable(props: DatabaseTableProps) {
  const { rows, created, selection, sort, hasSizes, isMeasuring, largestBytes, pathOf, onSort } = props;
  const { t } = useTranslation();
  const { locale } = useLocale();
  const createdRow = useRef<HTMLTableRowElement>(null);
  const isCreatedShown = rows?.some(({ name }) => name === created) ?? false;
  useEffect(() => {
    if (isCreatedShown) createdRow.current?.scrollIntoView?.({ block: "center" });
  }, [created, isCreatedShown]);

  return (
    <Table aria-label={t("browse.databases.title")} aria-busy={!rows} className="max-tablet:block">
      <thead className="max-tablet:sticky max-tablet:top-0 max-tablet:z-1 max-tablet:block max-tablet:bg-panel">
        <tr className="max-tablet:flex max-tablet:h-11 max-tablet:items-center max-tablet:border-b max-tablet:border-edge max-tablet:px-1">
          {selection && (
            <HeaderCell
              className={cn(HEADER, CHECK, "max-tablet:flex max-tablet:items-center max-tablet:pr-1 max-tablet:pl-3")}
            >
              <Checkbox aria-label={t("browse.databases.selectAll")} {...selection.allShown} />
            </HeaderCell>
          )}
          {COLUMNS.filter(({ key }) => key === "name" || hasSizes).map(({ key, label, className }) => (
            <SortHeader
              key={key}
              label={t(`browse.databases.${label}`)}
              direction={sort.key === key ? (sort.descending ? "descending" : "ascending") : undefined}
              onSort={() => onSort(key)}
              className={cn(HEADER, className, key === "name" && !selection && "tablet:*:pl-5")}
            />
          ))}
        </tr>
      </thead>
      <tbody className="max-tablet:block">
        {rows
          ? rows.map(({ name, totalBytes, isProtected }) => (
              <tr
                key={name}
                ref={name === created ? createdRow : undefined}
                data-selected={selection?.selected.has(name) || undefined}
                className={cn(ROW, "max-tablet:data-selected:bg-sel")}
              >
                {selection && (
                  <Cell className={cn(CELL, SELECTED, CHECK)}>
                    <Checkbox
                      aria-label={t("browse.databases.select", { name })}
                      title={isProtected ? t("browse.databases.protected") : undefined}
                      disabled={isProtected}
                      checked={selection.selected.has(name)}
                      onChange={() => selection.toggle(name)}
                    />
                  </Cell>
                )}
                <RowHeaderCell
                  className={cn(
                    CELL,
                    SELECTED,
                    "max-tablet:min-w-0 max-tablet:flex-1 max-tablet:text-sm",
                    !selection && "tablet:pl-5",
                  )}
                >
                  <span className="flex min-w-0 items-center gap-2.5">
                    <Link
                      to={pathOf(name)}
                      title={name}
                      className={cn(
                        "block min-w-0 text-link group-hover:underline after:absolute after:inset-0 max-tablet:wrap-anywhere max-tablet:whitespace-pre-wrap tablet:truncate tablet:whitespace-pre",
                        selection && "after:left-12",
                      )}
                    >
                      {name}
                    </Link>
                    {name === created && (
                      <span className="shrink-0 rounded-[4px] border border-ok px-1.5 font-sans text-[11px] text-ok">
                        {t("browse.databases.create.new")}
                      </span>
                    )}
                  </span>
                </RowHeaderCell>
                {hasSizes && (
                  <Cell className={cn(CELL, SELECTED, "max-tablet:text-[13px] tablet:pr-5")}>
                    {isMeasuring ? (
                      <Skeleton className="w-14 tablet:w-full" />
                    ) : (
                      <SizeBar bytes={totalBytes ?? 0} largestBytes={largestBytes}>
                        {totalBytes == null ? <UnknownValue /> : formatBytes(totalBytes, locale)}
                      </SizeBar>
                    )}
                  </Cell>
                )}
              </tr>
            ))
          : Array.from({ length: SKELETON_ROWS }, (_, index) => (
              <tr key={index} className={ROW}>
                {selection && <Cell className={cn(CELL, CHECK)} />}
                <RowHeaderCell className={cn(CELL, "max-tablet:flex-1", !selection && "tablet:pl-5")}>
                  <Skeleton className="w-40" />
                </RowHeaderCell>
                {hasSizes && (
                  <Cell className={cn(CELL, "tablet:pr-5")}>
                    <Skeleton className="w-14 tablet:w-full" />
                  </Cell>
                )}
              </tr>
            ))}
      </tbody>
    </Table>
  );
}
