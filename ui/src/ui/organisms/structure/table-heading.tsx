import { ChevronLeft } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import type { TableKind } from "@/client/api/generated/model";
import { schemaPath, structurePath, tablePath, tablesPath, type TableAddress } from "@/client/paths";

const TAB =
  "flex h-11 items-center px-3 text-muted -outline-offset-2! hover:text-fg aria-[current=page]:text-fg aria-[current=page]:shadow-[inset_0_-2px_var(--amber)] max-tablet:text-sm desktop:h-9";

type TableHeadingProps = {
  address: TableAddress;
  current: "data" | "structure";
  kind?: TableKind;
  children?: ReactNode;
};

export function TableHeading({ address, current, kind, children }: TableHeadingProps) {
  const { t } = useTranslation();
  const { connectionId, database, schema, table } = address;
  const isOnDiagram = kind === "table" || kind === "partitionedTable";

  return (
    <div className="flex shrink-0 items-center gap-x-4 max-tablet:flex-wrap border-b border-edge px-4 pt-1.5 tablet:px-5">
      <Link
        to={tablesPath(connectionId, database, schema)}
        className="flex h-11 shrink-0 items-center gap-1 text-muted hover:text-fg desktop:hidden"
      >
        <ChevronLeft aria-hidden className="size-4" />
        {t("browse.tables.title")}
      </Link>
      <h1 title={table} className="min-w-0 truncate font-mono text-base font-medium max-tablet:flex-1">
        {table}
      </h1>
      {kind && kind !== "table" && (
        <span className="shrink-0 rounded-[4px] border border-edge px-1.5 text-[11px] text-muted">
          {t(`structure.kind.${kind}`)}
        </span>
      )}
      <div className="flex shrink-0 grow items-center gap-3.5 max-tablet:order-last max-tablet:-mx-3 max-tablet:basis-full">
        <nav aria-label={t("structure.tabs")} className="flex gap-0.5">
          <Link to={tablePath(address)} aria-current={current === "data" ? "page" : undefined} className={TAB}>
            {t("structure.data")}
          </Link>
          <Link to={structurePath(address)} aria-current={current === "structure" ? "page" : undefined} className={TAB}>
            {t("structure.structure")}
          </Link>
        </nav>
        {isOnDiagram && (
          <Link
            to={`${schemaPath(connectionId, database, schema)}?${new URLSearchParams({ table })}`}
            className="ml-auto flex h-11 items-center text-link hover:underline max-tablet:mr-3 tablet:text-xs desktop:h-9"
          >
            {t("structure.showOnDiagram")}
          </Link>
        )}
      </div>
      {children}
    </div>
  );
}
