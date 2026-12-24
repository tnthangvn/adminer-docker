import { useVirtualizer } from "@tanstack/react-virtual";
import { ChevronDown, ChevronRight } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import type { RedisKey, RedisText } from "@/client/api/redis";
import { formatBytes, formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { formatDuration } from "@/client/redis/format-duration";
import type { KeyRow } from "@/client/redis/key-rows";
import { KeyName } from "@/ui/organisms/redis/key-name";
import { Checkbox } from "@/ui/primitives/checkbox";
import { Skeleton } from "@/ui/primitives/skeleton";
import { Cell, HeaderCell, RowHeaderCell, Table } from "@/ui/primitives/table";
import { cn } from "@/ui/utils";

const ROW =
  "group max-tablet:relative max-tablet:grid max-tablet:min-h-15 max-tablet:grid-cols-[32px_minmax(0,1fr)_auto] max-tablet:content-center max-tablet:items-center max-tablet:gap-x-3 max-tablet:border-b max-tablet:border-rule max-tablet:px-4 max-tablet:py-2 max-tablet:data-active:bg-sel";
const CELL =
  "max-tablet:block max-tablet:h-auto max-tablet:border-0 max-tablet:bg-transparent! max-tablet:p-0 tablet:group-data-active:bg-[linear-gradient(var(--sel),var(--sel))]";
const WIDE_ONLY = "tablet:@max-xl:hidden";
const SKELETON_ROWS = 12;
const INDENT = 20;

const estimateRowHeight = () => {
  if (matchMedia("(width < 700px)").matches) return 60;
  return matchMedia("(width < 1100px)").matches ? 44 : 32;
};

type KeyListProps = {
  rows?: KeyRow[];
  selected: ReadonlySet<string>;
  activeId?: string;
  scrollElement: HTMLDivElement | null;
  hrefOf: (key: RedisText) => string;
  onSelect: (ids: readonly string[], isSelected: boolean) => void;
  onToggle: (prefix: string) => void;
  allIds: readonly string[];
};

export function KeyList({ rows, allIds, scrollElement, ...rowProps }: KeyListProps) {
  const { t } = useTranslation();
  const { selected, onSelect } = rowProps;
  const virtualizer = useVirtualizer({
    count: rows?.length ?? 0,
    getScrollElement: () => scrollElement,
    estimateSize: estimateRowHeight,
    getItemKey: (index) => {
      const row = rows?.[index];
      return row ? `${row.kind}/${row.id}` : index;
    },
    overscan: 12,
  });
  const visible = virtualizer.getVirtualItems();
  const before = visible[0]?.start ?? 0;
  const after = virtualizer.getTotalSize() - (visible.at(-1)?.end ?? 0);
  const count = allIds.filter((id) => selected.has(id)).length;

  return (
    <Table
      aria-label={t("redis.keys.title")}
      aria-busy={!rows}
      aria-rowcount={rows && rows.length + 1}
      className="max-tablet:block"
    >
      <thead className="max-tablet:sticky max-tablet:top-0 max-tablet:z-1 max-tablet:block max-tablet:bg-panel">
        <tr className="max-tablet:flex max-tablet:h-11 max-tablet:items-center max-tablet:gap-3 max-tablet:border-b max-tablet:border-edge max-tablet:px-4">
          <HeaderCell className="max-tablet:static max-tablet:h-auto max-tablet:border-0 max-tablet:p-0 tablet:w-[46px] tablet:pr-0 tablet:pl-5">
            <Checkbox
              aria-label={t("redis.keys.selectAll")}
              disabled={allIds.length === 0}
              checked={count > 0 && count === allIds.length}
              isMixed={count > 0 && count < allIds.length}
              onChange={(event) => onSelect(allIds, event.target.checked)}
            />
          </HeaderCell>
          <HeaderCell className="max-tablet:static max-tablet:flex max-tablet:h-auto max-tablet:items-center max-tablet:border-0 max-tablet:pl-2">
            {t("redis.keys.name")}
          </HeaderCell>
          <HeaderCell className="w-[110px] max-tablet:hidden">{t("redis.keys.typeColumn")}</HeaderCell>
          <HeaderCell className={cn("w-[150px] max-tablet:hidden", WIDE_ONLY)}>{t("redis.keys.expires")}</HeaderCell>
          <HeaderCell className={cn("w-[110px] pr-5 text-right max-tablet:hidden", WIDE_ONLY)}>
            {t("redis.keys.size")}
          </HeaderCell>
        </tr>
      </thead>
      <tbody className="max-tablet:block">
        {rows ? (
          <>
            <Spacer height={before} />
            {visible.map(({ index, key }) => {
              const row = rows[index];
              if (!row) return null;
              const props = { ref: virtualizer.measureElement, index, ...rowProps };
              return row.kind === "group" ? (
                <GroupRow key={key} row={row} {...props} />
              ) : (
                <SingleRow key={key} row={row} {...props} />
              );
            })}
            <Spacer height={after} />
          </>
        ) : (
          Array.from({ length: SKELETON_ROWS }, (_, index) => <SkeletonRow key={index} />)
        )}
      </tbody>
    </Table>
  );
}

type RowProps<Row extends KeyRow> = Omit<KeyListProps, "rows" | "allIds" | "scrollElement"> & {
  ref: (element: HTMLTableRowElement | null) => void;
  index: number;
  row: Row;
};

function GroupRow({ ref, index, row, selected, onSelect, onToggle }: RowProps<Extract<KeyRow, { kind: "group" }>>) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const { id, ids, label, depth, isOpen } = row;
  const count = ids.filter((member) => selected.has(member)).length;
  const Arrow = isOpen ? ChevronDown : ChevronRight;

  return (
    <tr ref={ref} data-index={index} aria-rowindex={index + 2} className={ROW}>
      <Cell className={cn(CELL, "tablet:pr-0 tablet:pl-5")}>
        <Checkbox
          aria-label={t("redis.keys.selectGroup", { name: id })}
          checked={count > 0 && count === ids.length}
          isMixed={count > 0 && count < ids.length}
          onChange={(event) => onSelect(ids, event.target.checked)}
        />
      </Cell>
      <RowHeaderCell colSpan={2} className={cn(CELL, "p-0 max-tablet:col-span-2 max-tablet:text-sm")}>
        <button
          type="button"
          aria-expanded={isOpen}
          onClick={() => onToggle(id)}
          className="flex min-h-8 w-full items-center gap-1.5 text-left -outline-offset-2! max-desktop:min-h-11 tablet:px-3"
        >
          <Arrow aria-hidden style={{ marginLeft: depth * INDENT }} className="size-3.5 shrink-0 text-muted" />
          <span className="truncate">{label}</span>
          <span className="shrink-0 font-sans text-[11px] text-muted">
            {t("redis.databases.keys", { count: ids.length, value: formatNumber(ids.length, locale) })}
          </span>
        </button>
      </RowHeaderCell>
      <Cell colSpan={2} className={cn("max-tablet:hidden", WIDE_ONLY)} />
    </tr>
  );
}

function SingleRow({
  ref,
  index,
  row,
  selected,
  activeId,
  hrefOf,
  onSelect,
}: RowProps<Extract<KeyRow, { kind: "key" }>>) {
  const { t } = useTranslation();
  const { id, item, label, depth } = row;
  const isSelected = selected.has(id);
  const isActive = id === activeId;

  return (
    <tr
      ref={ref}
      data-index={index}
      data-active={isActive || isSelected || undefined}
      aria-rowindex={index + 2}
      className={ROW}
    >
      <Cell className={cn(CELL, "max-tablet:row-span-2 tablet:pr-0 tablet:pl-5")}>
        <Checkbox
          aria-label={t("redis.keys.select", { name: item.key.text })}
          checked={isSelected}
          onChange={(event) => onSelect([id], event.target.checked)}
        />
      </Cell>
      <RowHeaderCell className={cn(CELL, "max-tablet:col-span-2 max-tablet:text-sm")}>
        <span className="flex items-center gap-2" style={{ paddingLeft: depth * INDENT }}>
          <Link
            to={{ search: hrefOf(item.key) }}
            title={item.key.text}
            aria-label={item.key.text || undefined}
            aria-current={isActive || undefined}
            className="flex min-w-0 items-center gap-2 text-link hover:underline max-tablet:after:absolute max-tablet:after:inset-0 max-tablet:after:left-12 tablet:max-desktop:leading-[43px]"
          >
            <KeyName name={item.key} label={label} />
          </Link>
        </span>
      </RowHeaderCell>
      <Cell className={cn(CELL, "font-sans text-muted max-tablet:col-start-2 max-tablet:row-start-2")}>
        {t(`redis.type.${item.type}`)}
      </Cell>
      <Cell className={cn(CELL, WIDE_ONLY, "font-sans max-tablet:hidden")}>
        <Expiry item={item} />
      </Cell>
      <Cell
        className={cn(CELL, WIDE_ONLY, "text-right text-num max-tablet:col-start-3 max-tablet:row-start-2 tablet:pr-5")}
      >
        <Size bytes={item.bytes} />
      </Cell>
    </tr>
  );
}

export function Expiry({ item }: { item: RedisKey }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  return item.ttlMs == null ? (
    <span className="text-muted">{t("redis.keys.never")}</span>
  ) : (
    <span className="text-date">{formatDuration(item.ttlMs, locale)}</span>
  );
}

export function Size({ bytes }: { bytes?: number | null }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  if (bytes != null) return formatBytes(bytes, locale);
  return <span className="font-sans text-muted">{t("redis.keys.unknown")}</span>;
}

function SkeletonRow() {
  return (
    <tr className={ROW}>
      <Cell className={cn(CELL, "max-tablet:row-span-2")} />
      <RowHeaderCell className={CELL}>
        <Skeleton className="w-40" />
      </RowHeaderCell>
      <Cell className="max-tablet:hidden">
        <Skeleton className="w-12" />
      </Cell>
      <Cell className={cn("max-tablet:hidden", WIDE_ONLY)}>
        <Skeleton className="w-16" />
      </Cell>
      <Cell className={cn("max-tablet:hidden", WIDE_ONLY)}>
        <Skeleton className="ml-auto w-12" />
      </Cell>
    </tr>
  );
}

function Spacer({ height }: { height: number }) {
  if (height <= 0) return null;
  return (
    <tr aria-hidden className="max-tablet:block" style={{ height }}>
      <td className="p-0" />
    </tr>
  );
}
