import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import type { Cell, Column } from "@/client/api/generated/model";
import { formatJson } from "@/client/table-data/format-json";
import { cellColor } from "@/ui/cell-color";

type ShownColumn = Pick<Column, "name" | "type" | "kind">;
type RowDetailsProps<Shown extends ShownColumn> = {
  columns: Shown[];
  cells: (Cell | null)[];
  hrefOf?: (column: Shown) => ((text: string) => string) | undefined;
  below?: (column: Shown, cell: Cell | null) => ReactNode;
  children?: ReactNode;
};

const CUT_BINARY_LENGTH = 200;

export function RowDetails<Shown extends ShownColumn>(props: RowDetailsProps<Shown>) {
  const { columns, cells, hrefOf, below, children } = props;
  const { t } = useTranslation();

  const show = (column: Shown, cell: Cell | null): ReactNode => {
    if (!cell) return <span className="text-muted italic">NULL</span>;
    const path = cell.truncated ? undefined : hrefOf?.(column)?.(cell.text);
    if (path) {
      return (
        <Link to={path} className="text-link hover:underline">
          {cell.text}
        </Link>
      );
    }
    return (
      <>
        <span className={cellColor(column.kind)}>
          {column.kind === "json"
            ? formatJson(cell.text)
            : column.kind === "binary" && cell.truncated
              ? cell.text.slice(0, CUT_BINARY_LENGTH)
              : cell.text}
          {cell.truncated && "…"}
        </span>
        {cell.text === "" && <span className="text-muted">{t("data.emptyText")}</span>}
      </>
    );
  };

  return (
    <div className="min-h-0 flex-1 overflow-auto">
      <dl className="py-2">
        {columns.map((column, index) => (
          <div
            key={column.name}
            className="px-4 py-[5px] hover:bg-raise max-tablet:border-b max-tablet:border-rule max-tablet:py-2"
          >
            <dt title={column.type} className="font-mono text-[11px] text-muted max-tablet:text-xs">
              {column.name}
            </dt>
            <dd className="font-mono text-xs wrap-anywhere whitespace-pre-wrap max-tablet:text-[15px]">
              {show(column, cells[index] ?? null)}
              {below?.(column, cells[index] ?? null)}
            </dd>
          </div>
        ))}
      </dl>
      {children}
    </div>
  );
}
