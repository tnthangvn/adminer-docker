import type { TFunction } from "i18next";
import { memo, type Ref } from "react";
import type { Table } from "@/client/api/generated/model";
import { formatBytes, formatNumber } from "@/client/format";
import type { Locale } from "@/client/i18n";
import { Cell, RowHeaderCell } from "@/ui/primitives/table";
import { cn } from "@/ui/utils";

export const ROW =
  "group max-tablet:grid max-tablet:min-h-15 max-tablet:grid-cols-[minmax(0,1fr)_auto] max-tablet:content-center max-tablet:items-center max-tablet:gap-x-3 max-tablet:border-b max-tablet:border-rule max-tablet:px-4 max-tablet:py-2";
export const CELL = "max-tablet:block max-tablet:h-auto max-tablet:border-0 max-tablet:p-0";

type TableListRowProps = {
  ref: Ref<HTMLTableRowElement>;
  index: number;
  table: Table;
  largestBytes: number;
  locale: Locale;
  t: TFunction;
};

export const TableListRow = memo(function TableListRow({
  ref,
  index,
  table,
  largestBytes,
  locale,
  t,
}: TableListRowProps) {
  const { name, kind, rowEstimate, dataBytes, indexBytes, totalBytes } = table;
  const isView = kind === "view" || kind === "materializedView";
  const bytes = (value: number | null | undefined) => (value == null ? <Unknown t={t} /> : formatBytes(value, locale));

  return (
    <tr ref={ref} data-index={index} aria-rowindex={index + 2} className={ROW}>
      <RowHeaderCell className={cn(CELL, "max-tablet:text-sm tablet:pl-5")}>
        <span className="flex items-center gap-2">
          <span title={name} className="truncate">
            {name}
          </span>
          {isView && (
            <span className="shrink-0 rounded-[4px] border border-edge px-1.5 font-sans text-[11px] text-muted">
              {t(`browse.tables.kind.${kind}`)}
            </span>
          )}
        </span>
      </RowHeaderCell>
      <Cell
        className={cn(CELL, "text-right text-num max-tablet:col-span-2 max-tablet:row-start-2 max-tablet:text-left")}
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
      <Cell className="text-right max-tablet:hidden">{bytes(dataBytes)}</Cell>
      <Cell className="text-right max-tablet:hidden">{bytes(indexBytes)}</Cell>
      <Cell className={cn(CELL, "max-tablet:col-start-2 max-tablet:row-start-1 max-tablet:text-[13px] tablet:pr-5")}>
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
