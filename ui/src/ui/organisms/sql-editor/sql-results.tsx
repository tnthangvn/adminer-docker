import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { StatementResult } from "@/client/api/generated/model";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { withUniqueNames } from "@/client/sql/results";
import { StatementCard } from "@/ui/organisms/sql-editor/statement-card";
import { RowDetails } from "@/ui/organisms/table-data/row-details";
import { SidePanel } from "@/ui/organisms/table-data/side-panel";

type SqlResultsProps = {
  results: StatementResult[];
  isTransaction: boolean;
  hasOpenTransaction: boolean;
  commitsItself: boolean;
};

export function SqlResults({ results, isTransaction, hasOpenTransaction, commitsItself }: SqlResultsProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const [open, setOpen] = useState<{ card: number; row: number }>();
  const columns = useMemo(() => results.map((result) => withUniqueNames(result.columns ?? [])), [results]);

  const failed = results.filter(({ error }) => error).length;
  const count = (value: number) => ({ count: value, value: formatNumber(value, locale) });
  const openRows = open ? (results[open.card]?.rows ?? []) : [];
  const step = (by: number) => {
    const row = (open?.row ?? 0) + by;
    return open && openRows[row] ? () => setOpen({ ...open, row }) : undefined;
  };

  return (
    <div className="flex h-full min-h-0">
      <div className="flex min-w-0 flex-1 flex-col gap-4 overflow-auto px-4 py-3">
        {hasOpenTransaction && (
          <div role="alert" className="shrink-0 rounded-[7px] border border-bin bg-panel px-4 py-2.5">
            <p className="font-semibold text-bin">{t("query.result.openTransaction")}</p>
            <p className="text-xs text-muted">{t("query.result.openTransactionHint")}</p>
          </div>
        )}
        {isTransaction && failed > 0 && (
          <p role="alert" className="shrink-0 font-semibold text-bin">
            {t(commitsItself ? "query.result.undoneMostly" : "query.result.undone")}
          </p>
        )}
        {results.length > 1 && (
          <p className="shrink-0">
            {t("query.result.summary", count(results.length))}
            {failed > 0 && <span className="text-bin">, {t("query.result.failed", count(failed))}</span>}
          </p>
        )}
        {results.map((result, card) => (
          <StatementCard
            key={card}
            result={result}
            columns={columns[card]!}
            number={card + 1}
            isOnly={results.length === 1}
            openRow={open?.card === card ? open.row : undefined}
            onOpenRow={(row) => setOpen({ card, row })}
          />
        ))}
      </div>
      {open && (
        <SidePanel
          key={open.card}
          title={t("data.rowTitle", { number: formatNumber(open.row + 1, locale) })}
          onPrevious={step(-1)}
          onNext={step(1)}
          onClose={() => setOpen(undefined)}
        >
          <RowDetails columns={columns[open.card]!} cells={openRows[open.row] ?? []} />
        </SidePanel>
      )}
    </div>
  );
}
