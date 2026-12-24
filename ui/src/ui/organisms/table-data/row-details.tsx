import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import type { Cell, Column } from "@/client/api/generated/model";
import { formatJson } from "@/client/table-data/format-json";
import { cellColor } from "@/ui/cell-color";

type RowDetailsProps = {
  columns: Column[];
  cells: (Cell | null)[];
  hrefOf: (column: Column) => ((text: string) => string) | undefined;
};

export function RowDetails({ columns, cells, hrefOf }: RowDetailsProps) {
  const { t } = useTranslation();

  const show = (column: Column, cell: Cell | null): ReactNode => {
    if (!cell) return <span className="text-muted italic">NULL</span>;
    const path = cell.truncated ? undefined : hrefOf(column)?.(cell.text);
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
          {column.kind === "json" ? formatJson(cell.text) : cell.text}
          {cell.truncated && "…"}
        </span>
        {cell.text === "" && <span className="text-muted">{t("data.emptyText")}</span>}
      </>
    );
  };

  return (
    <dl className="min-h-0 flex-1 overflow-auto py-2">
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
          </dd>
        </div>
      ))}
    </dl>
  );
}
