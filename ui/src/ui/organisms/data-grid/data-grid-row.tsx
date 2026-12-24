import type { TFunction } from "i18next";
import { memo } from "react";
import type { Cell as CellData, ColumnKind } from "@/client/api/generated/model";
import { cellColor } from "@/ui/cell-color";
import { Checkbox } from "@/ui/primitives/checkbox";
import { Cell, RowHeaderCell } from "@/ui/primitives/table";
import { cn } from "@/ui/utils";

export type GridColumn = {
  index: number;
  name: string;
  kind: ColumnKind;
  detail?: string;
  width: number;
  isPinned?: boolean;
  hrefOf?: (text: string) => string;
};
export type PlacedColumn = GridColumn & { position: number; left?: number };

const CELL =
  "overflow-hidden text-ellipsis max-desktop:h-11 group-data-selected:bg-[linear-gradient(var(--sel),var(--sel))]";
export const STICKY = "sticky z-1 bg-ink";
export const SPACER = "border-b border-rule p-0";

type DataGridRowProps = {
  index: number;
  number: number;
  cells: (CellData | null)[];
  sticky: PlacedColumn[];
  scrolled: PlacedColumn[];
  before: number;
  hasCheckbox: boolean;
  isChecked: boolean;
  isActive: boolean;
  canOpen: boolean;
  t: TFunction;
};

export const DataGridRow = memo(function DataGridRow(props: DataGridRowProps) {
  const { index, number, cells, sticky, scrolled, before, hasCheckbox, isChecked, isActive, canOpen, t } = props;

  return (
    <tr data-row={index} aria-rowindex={index + 2} data-selected={isChecked || isActive || undefined} className="group">
      <RowHeaderCell aria-colindex={1} className={cn(CELL, STICKY, "left-0 px-2 shadow-[inset_-1px_0_var(--edge)]")}>
        <span className="flex h-full items-center gap-1.5">
          {hasCheckbox && (
            <Checkbox data-check readOnly checked={isChecked} aria-label={t("data.selectRow", { number })} />
          )}
          {canOpen ? (
            <button
              type="button"
              data-open
              aria-label={t("data.openRow", { number })}
              className="h-full flex-1 text-right text-muted -outline-offset-2! hover:text-here"
            >
              {number}
            </button>
          ) : (
            <span className="flex-1 text-right text-muted">{number}</span>
          )}
        </span>
      </RowHeaderCell>
      {sticky.map((column) => renderCell(column, cells[column.index] ?? null))}
      <td aria-hidden className={SPACER} style={{ width: before }} />
      {scrolled.map((column) => renderCell(column, cells[column.index] ?? null))}
      <td aria-hidden className={SPACER} />
    </tr>
  );
});

function renderCell({ name, kind, position, left, hrefOf }: PlacedColumn, cell: CellData | null) {
  const text = cell && (cell.truncated ? `${cell.text}…` : cell.text);

  return (
    <Cell
      key={name}
      data-column={name}
      aria-colindex={position}
      style={left === undefined ? undefined : { left }}
      className={cn(
        CELL,
        left !== undefined && STICKY,
        kind === "number" && "text-right",
        kind === "json" && cell && "cursor-pointer",
        cell ? cellColor(kind) : "text-muted italic",
      )}
    >
      {cell === null ? (
        "NULL"
      ) : hrefOf && !cell.truncated ? (
        <a href={hrefOf(cell.text)} className="text-link hover:underline">
          {text}
        </a>
      ) : (
        text
      )}
    </Cell>
  );
}
