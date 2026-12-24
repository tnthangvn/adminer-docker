import { useVirtualizer } from "@tanstack/react-virtual";
import { useCallback, useLayoutEffect, useMemo, useState, type MouseEvent } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import type { Cell, Sort } from "@/client/api/generated/model";
import { MIN_COLUMN_WIDTH } from "@/client/table-data/column-layout";
import { SortHeader } from "@/ui/molecules/sort-header";
import {
  DataGridRow,
  SPACER,
  STICKY,
  type GridColumn,
  type PlacedColumn,
} from "@/ui/organisms/data-grid/data-grid-row";
import { ResizeHandle } from "@/ui/organisms/data-grid/resize-handle";
import { useDevice } from "@/ui/organisms/schema-canvas/use-device";
import { Checkbox } from "@/ui/primitives/checkbox";
import { HeaderCell, Table } from "@/ui/primitives/table";
import { cn } from "@/ui/utils";

export type { GridColumn };
export type CellEvent = { row: number; column: string; element: HTMLElement };

type DataGridProps = {
  label: string;
  columns: GridColumn[];
  rows: (Cell | null)[][];
  firstNumber?: number;
  isBusy?: boolean;
  sorts?: Sort[];
  checked?: ReadonlySet<number>;
  activeRow?: number;
  onSort?: (column: string) => void;
  onResize?: (column: string, width: number) => void;
  onCheck?: (rows: number[], isChecked: boolean) => void;
  onOpenRow?: (row: number) => void;
  onCellClick?: (event: CellEvent) => void;
  onCellDoubleClick?: (event: CellEvent) => void;
};

const NO_ROWS: ReadonlySet<number> = new Set();
const CHECKBOX_WIDTH = 28;

export function DataGrid(props: DataGridProps) {
  const { label, columns, rows, firstNumber = 1, isBusy, sorts, checked = NO_ROWS, activeRow } = props;
  const { onSort, onResize, onCheck, onOpenRow, onCellClick, onCellDoubleClick } = props;
  const { t } = useTranslation();
  const navigate = useNavigate();
  const device = useDevice();
  const [scroller, setScroller] = useState<HTMLDivElement | null>(null);
  const [resizing, setResizing] = useState<{ name: string; width: number }>();
  const [lastChecked, setLastChecked] = useState(0);
  const rowHeight = device === "desktop" ? 32 : 44;
  const isPhone = device === "phone";
  const numberWidth =
    24 + String(firstNumber + rows.length).length * 8 + (onCheck ? CHECKBOX_WIDTH + (device === "desktop" ? 0 : 6) : 0);

  const { sticky, scrolled, fixedWidth } = useMemo(() => {
    let left = numberWidth;
    const sticky: PlacedColumn[] = [];
    const scrolled: PlacedColumn[] = [];
    columns.forEach((column, order) => {
      const width = resizing?.name === column.name ? resizing.width : column.width;
      const placed = { ...column, width, position: order + 2 };
      if (column.isPinned && !isPhone) {
        sticky.push({ ...placed, left });
        left += width;
      } else {
        scrolled.push(placed);
      }
    });
    return { sticky, scrolled, fixedWidth: left };
  }, [columns, isPhone, numberWidth, resizing]);

  const rowVirtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller,
    estimateSize: () => rowHeight,
    getItemKey: useCallback((index: number) => `${rowHeight}:${index}`, [rowHeight]),
    overscan: 8,
  });
  const columnVirtualizer = useVirtualizer({
    horizontal: true,
    count: scrolled.length,
    getScrollElement: () => scroller,
    estimateSize: (index) => scrolled[index]?.width ?? 0,
    getItemKey: useCallback((index: number) => scrolled[index]?.name ?? index, [scrolled]),
    paddingStart: fixedWidth,
    overscan: 2,
  });

  const rowItems = rowVirtualizer.getVirtualItems();
  const columnItems = columnVirtualizer.getVirtualItems();
  const firstColumn = columnItems[0]?.index ?? 0;
  const lastColumn = columnItems.at(-1)?.index ?? -1;
  const shown = useMemo(() => scrolled.slice(firstColumn, lastColumn + 1), [scrolled, firstColumn, lastColumn]);
  const before = (columnItems[0]?.start ?? fixedWidth) - fixedWidth;
  const totalWidth = columnVirtualizer.getTotalSize();
  const above = rowItems[0]?.start ?? 0;
  const below = rowVirtualizer.getTotalSize() - (rowItems.at(-1)?.end ?? 0);
  const checkedCount = checked.size;

  useLayoutEffect(() => {
    if (scroller) scroller.scrollTop = 0;
  }, [scroller, firstNumber, sorts]);

  const cellAt = ({ target }: MouseEvent): (CellEvent & { target: HTMLElement }) | undefined => {
    if (!(target instanceof HTMLElement)) return undefined;
    const element = target.closest<HTMLElement>("[data-column]") ?? target;
    const row = Number(target.closest<HTMLElement>("[data-row]")?.dataset.row ?? NaN);
    return Number.isNaN(row) ? undefined : { row, column: element.dataset.column ?? "", element, target };
  };

  const click = (event: MouseEvent) => {
    const cell = cellAt(event);
    if (!cell) return;
    const { row, column, element, target } = cell;
    const link = target.closest("a");
    if (link) {
      if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      void navigate(link.getAttribute("href") ?? "");
    } else if (target.closest("[data-check]")) {
      const start = event.shiftKey ? lastChecked : row;
      const [from, to] = [Math.min(start, row), Math.max(start, row)];
      onCheck?.(
        Array.from({ length: to - from + 1 }, (_, index) => from + index),
        !checked.has(row),
      );
      setLastChecked(row);
    } else if (target.closest("[data-open]")) {
      onOpenRow?.(row);
    } else if (column) {
      onCellClick?.({ row, column, element });
    }
  };

  const doubleClick = (event: MouseEvent) => {
    const cell = cellAt(event);
    if (cell?.column && !cell.target.closest("a")) onCellDoubleClick?.(cell);
  };

  const renderHeader = ({ name, kind, detail, width, left, position }: PlacedColumn) => {
    const sort = sorts?.find(({ column }) => column === name);
    const cellProps = {
      "aria-colindex": position,
      title: detail ? `${name} ${detail}` : name,
      style: { width, left },
      className: cn("font-mono", left === undefined ? "sticky" : "sticky z-3"),
    };
    const handle = onResize && !isPhone && (
      <ResizeHandle
        label={t("data.resizeColumn", { name })}
        width={width}
        onMove={(next) => setResizing({ name, width: Math.max(MIN_COLUMN_WIDTH, next) })}
        onEnd={(next) => {
          setResizing(undefined);
          onResize(name, Math.max(MIN_COLUMN_WIDTH, next));
        }}
      />
    );

    return onSort ? (
      <SortHeader
        key={name}
        label={name}
        direction={sort && (sort.descending ? "descending" : "ascending")}
        alignEnd={kind === "number"}
        onSort={() => onSort(name)}
        {...cellProps}
      >
        {handle}
      </SortHeader>
    ) : (
      <HeaderCell key={name} {...cellProps} className={cn(cellProps.className, kind === "number" && "text-right")}>
        <span className="block truncate">{name}</span>
        {handle}
      </HeaderCell>
    );
  };

  return (
    <div ref={setScroller} className="min-h-0 flex-1 overflow-auto [font-variant-ligatures:none]">
      <Table
        aria-label={label}
        aria-busy={isBusy}
        aria-rowcount={rows.length + 1}
        aria-colcount={columns.length + 1}
        className={cn(isBusy && "opacity-60")}
        style={{ width: totalWidth }}
      >
        <thead className="[&_th]:z-2 max-desktop:[&_th]:h-11">
          <tr aria-rowindex={1}>
            <HeaderCell
              aria-colindex={1}
              style={{ width: numberWidth }}
              className={cn(STICKY, "left-0 z-3! bg-panel px-2 shadow-[inset_-1px_0_var(--edge)]")}
            >
              {onCheck ? (
                <Checkbox
                  aria-label={t("data.selectPage")}
                  checked={checkedCount > 0 && checkedCount === rows.length}
                  isMixed={checkedCount > 0 && checkedCount < rows.length}
                  onChange={(event) =>
                    onCheck(
                      rows.map((_, index) => index),
                      event.target.checked,
                    )
                  }
                />
              ) : (
                <span className="sr-only">{t("data.rowNumber")}</span>
              )}
            </HeaderCell>
            {sticky.map(renderHeader)}
            <td aria-hidden className={cn(SPACER, "sticky top-0 border-edge bg-panel")} style={{ width: before }} />
            {shown.map(renderHeader)}
            <td aria-hidden className={cn(SPACER, "sticky top-0 border-edge bg-panel")} />
          </tr>
        </thead>
        <tbody onClick={click} onDoubleClick={doubleClick}>
          <SpacerRow height={above} />
          {rowItems.map(({ index }) => (
            <DataGridRow
              key={index}
              index={index}
              number={firstNumber + index}
              cells={rows[index] ?? []}
              sticky={sticky}
              scrolled={shown}
              before={before}
              hasCheckbox={onCheck !== undefined}
              isChecked={checked.has(index)}
              isActive={activeRow === index}
              canOpen={onOpenRow !== undefined}
              t={t}
            />
          ))}
          <SpacerRow height={below} />
        </tbody>
      </Table>
    </div>
  );
}

function SpacerRow({ height }: { height: number }) {
  if (height <= 0) return null;
  return (
    <tr aria-hidden style={{ height }}>
      <td className="p-0" />
    </tr>
  );
}
