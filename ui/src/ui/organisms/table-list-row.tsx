import type { TFunction } from "i18next";
import { memo, type Ref } from "react";
import { Link } from "react-router";
import type { Table } from "@/client/api/generated/model";
import { formatBytes, formatNumber } from "@/client/format";
import type { Locale } from "@/client/i18n";
import type { ListedGroup } from "@/client/table-groups";
import { Checkbox } from "@/ui/primitives/checkbox";
import { Cell, RowHeaderCell } from "@/ui/primitives/table";
import { cn } from "@/ui/utils";

export const ROW =
  "group max-tablet:grid max-tablet:min-h-15 max-tablet:relative max-tablet:grid-cols-[32px_minmax(0,1fr)_auto] max-tablet:content-center max-tablet:items-center max-tablet:gap-x-3 max-tablet:border-b max-tablet:border-rule max-tablet:px-4 max-tablet:py-2";
export const CELL = "max-tablet:block max-tablet:h-auto max-tablet:border-0 max-tablet:bg-transparent! max-tablet:p-0";
const SELECTED = "tablet:group-data-selected:bg-[linear-gradient(var(--sel),var(--sel))]";

type TableListRowProps = {
  ref: Ref<HTMLTableRowElement>;
  index: number;
  table: Table;
  path: string;
  isSelected: boolean;
  group?: ListedGroup;
  onSelect: (name: string) => void;
  largestBytes: number;
  locale: Locale;
  t: TFunction;
};

export const TableListRow = memo(function TableListRow({
  ref,
  index,
  table,
  path,
  isSelected,
  group,
  onSelect,
  largestBytes,
  locale,
  t,
}: TableListRowProps) {
  const { name, kind, rowEstimate, dataBytes, indexBytes, totalBytes } = table;
  const isView = kind === "view" || kind === "materializedView";
  const bytes = (value: number | null | undefined) => (value == null ? <Unknown t={t} /> : formatBytes(value, locale));

  return (
    <tr
      ref={ref}
      data-index={index}
      data-selected={isSelected || undefined}
      aria-rowindex={index + 2}
      className={cn(ROW, "max-tablet:data-selected:bg-sel")}
    >
      <Cell className={cn(CELL, SELECTED, "max-tablet:row-span-2 tablet:pr-0 tablet:pl-5")}>
        <Checkbox
          aria-label={t("browse.tables.select", { name })}
          checked={isSelected}
          onChange={() => onSelect(name)}
        />
      </Cell>
      <RowHeaderCell className={cn(CELL, SELECTED, "max-tablet:text-sm")}>
        <span className="flex items-center gap-2">
          <Link
            to={path}
            title={name}
            className="truncate text-link hover:underline max-tablet:after:absolute max-tablet:after:inset-0 max-tablet:after:left-12 tablet:max-desktop:leading-[43px]"
          >
            {name}
          </Link>
          {isView && (
            <span className="shrink-0 rounded-[4px] border border-edge px-1.5 font-sans text-[11px] text-muted">
              {t(`browse.tables.kind.${kind}`)}
            </span>
          )}
        </span>
      </RowHeaderCell>
      {group && (
        <Cell className={cn(SELECTED, "max-desktop:hidden", group.name === null && "font-sans")}>
          <span className="block truncate text-muted">{group.name ?? t("schema.unlinked")}</span>
        </Cell>
      )}
      <Cell
        className={cn(
          CELL,
          SELECTED,
          "text-right text-num max-tablet:col-span-2 max-tablet:col-start-2 max-tablet:row-start-2 max-tablet:text-left",
        )}
      >
        {rowEstimate == null ? (
          <Unknown t={t} />
        ) : (
          <>
            {formatNumber(rowEstimate, locale)}
            <span className="text-muted tablet:hidden"> {t("browse.tables.rowsUnit")}</span>
          </>
        )}
      </Cell>
      <Cell className={cn(SELECTED, "text-right max-tablet:hidden")}>{bytes(dataBytes)}</Cell>
      <Cell className={cn(SELECTED, "text-right max-tablet:hidden")}>{bytes(indexBytes)}</Cell>
      <Cell
        className={cn(
          CELL,
          SELECTED,
          "max-tablet:col-start-3 max-tablet:row-start-1 max-tablet:text-[13px] tablet:pr-5",
        )}
      >
        <span className="flex items-center gap-2.5">
          <span className="tablet:w-[62px] tablet:shrink-0">{bytes(totalBytes)}</span>
          <span aria-hidden className="h-1.5 flex-1 overflow-hidden rounded-[3px] bg-raise max-tablet:hidden">
            <span
              className="block h-full rounded-[3px] bg-wire"
              style={{ width: `${largestBytes ? ((totalBytes ?? 0) / largestBytes) * 100 : 0}%` }}
            />
          </span>
        </span>
      </Cell>
    </tr>
  );
});

function Unknown({ t }: { t: TFunction }) {
  return (
    <span className="text-muted">
      <span aria-hidden>–</span>
      <span className="sr-only">{t("browse.tables.unknown")}</span>
    </span>
  );
}
