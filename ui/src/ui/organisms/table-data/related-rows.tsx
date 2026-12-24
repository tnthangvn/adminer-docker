import { ChevronDown, ChevronRight } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { useCountRows } from "@/client/api/generated/browse/browse";
import type { Cell, TableReference } from "@/client/api/generated/model";
import { useGetTableStructure } from "@/client/api/generated/schema/schema";
import { formatNumber } from "@/client/format";
import { useErrorText } from "@/client/hooks/use-error-text";
import { useLocale } from "@/client/hooks/use-locale";
import { tablePath, type TableAddress } from "@/client/paths";
import { referencedTable } from "@/client/table-data/referenced-table";
import { requestFilters, writeTableView, type RowFilter } from "@/client/table-data/table-view";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { Skeleton } from "@/ui/primitives/skeleton";

type RelatedRowsProps = { address: TableAddress; cellOf: (columnName: string) => Cell | null | undefined };

export function RelatedRows({ address, cellOf }: RelatedRowsProps) {
  const { connectionId, database, schema, table } = address;
  const { t } = useTranslation();
  const [isOpen, setIsOpen] = useState(false);
  const { data, error } = useGetTableStructure(connectionId, database, schema, table, {
    query: { enabled: isOpen },
  });
  const Arrow = isOpen ? ChevronDown : ChevronRight;

  return (
    <section className="border-t border-edge">
      <button
        type="button"
        aria-expanded={isOpen}
        onClick={() => setIsOpen(!isOpen)}
        className="flex h-11 w-full items-center gap-1.5 px-4 text-left text-xs text-muted -outline-offset-2! hover:text-fg desktop:h-9"
      >
        <Arrow aria-hidden className="size-3.5" />
        {t("data.related.title")}
      </button>
      {isOpen && (
        <div className="px-4 pb-3 text-xs">
          {error ? (
            <MutationError error={error} />
          ) : !data ? (
            <div role="status" aria-label={t("app.loading")}>
              <Skeleton className="w-40" />
            </div>
          ) : data.referencedBy.length === 0 ? (
            <p className="text-muted">{t("data.related.none")}</p>
          ) : (
            <ul className="flex flex-col">
              {data.referencedBy.map((reference) => (
                <RelatedTable
                  key={JSON.stringify([reference.schema, reference.table, reference.name])}
                  address={address}
                  reference={reference}
                  cellOf={cellOf}
                />
              ))}
            </ul>
          )}
        </div>
      )}
    </section>
  );
}

function RelatedTable({ address, reference, cellOf }: RelatedRowsProps & { reference: TableReference }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const errorText = useErrorText();
  const { columns, referencedColumns } = reference;
  const target = referencedTable(address, reference);
  const filters = columns.flatMap<RowFilter>((column, index) => {
    const cell = cellOf(referencedColumns[index]!);
    return cell?.text && !cell.truncated ? [{ column, op: "eq", value: cell.text }] : [];
  });
  const canFind = filters.length === columns.length;
  const { data, error } = useCountRows(
    target.connectionId,
    target.database,
    target.schema,
    target.table,
    { filters: requestFilters(filters) },
    { query: { enabled: canFind, refetchOnWindowFocus: false } },
  );
  const name = reference.schema === address.schema ? reference.table : `${reference.schema}.${reference.table}`;
  const total = data && formatNumber(data.count, locale);

  return (
    <li className="flex min-h-11 items-center gap-3 border-b border-rule last:border-b-0 desktop:min-h-8">
      <span className="min-w-0 flex-1 font-mono wrap-anywhere">
        {canFind ? (
          <Link
            to={tablePath(target) + writeTableView({ filters, sorts: [], page: 1, limit: 100 })}
            className="text-link hover:underline"
          >
            {name}
          </Link>
        ) : (
          name
        )}{" "}
        <span className="text-muted">({columns.join(", ")})</span>
      </span>
      <span title={error ? errorText(error) : undefined} className="shrink-0 text-muted">
        {!canFind
          ? t("data.related.noValue")
          : error
            ? t("data.related.notCounted")
            : data
              ? t(data.exact ? "data.related.rows" : "data.related.aboutRows", { count: data.count, value: total })
              : "…"}
      </span>
    </li>
  );
}
