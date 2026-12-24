import { useTranslation } from "react-i18next";
import { formatNumber } from "@/client/format";
import type { ImportResult } from "@/client/hooks/use-import";
import { useLocale } from "@/client/hooks/use-locale";
import { HeaderCell, Table } from "@/ui/primitives/table";

const CELL = "border-b border-rule px-3 py-2 align-top";

type ImportOutcomeProps = { result: ImportResult; isUndone: boolean; commitsItself: boolean };

export function ImportOutcome({ result, isUndone, commitsItself }: ImportOutcomeProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const count = (value: number) => ({ count: value, value: formatNumber(value, locale) });

  if ("rows" in result) {
    return (
      <p role="status" className="text-ok">
        {t("transfer.import.rows", count(result.rows))}
      </p>
    );
  }

  const { statements, failed, errors, elapsedMs } = result;
  return (
    <div className="flex flex-col gap-3">
      <div role="status">
        <p className={failed ? undefined : "text-ok"}>
          {t("transfer.import.statements", { ...count(statements), time: formatNumber(elapsedMs / 1000, locale, 1) })}
        </p>
        {failed > 0 && (
          <p className="text-bin">
            {t("transfer.import.failedStatements", count(failed))}
            {failed > errors.length &&
              `. ${t("transfer.import.firstErrors", { value: formatNumber(errors.length, locale) })}`}
          </p>
        )}
        {isUndone && <p>{t(commitsItself ? "transfer.import.undoneMostly" : "transfer.import.undone")}</p>}
      </div>
      {errors.length > 0 && (
        <div className="max-h-[46dvh] overflow-auto rounded-[7px] border border-edge bg-panel">
          <Table aria-label={t("transfer.import.errors")}>
            <thead>
              <tr>
                <HeaderCell className="w-20 text-right">{t("transfer.import.line")}</HeaderCell>
                <HeaderCell className="w-24 text-right max-tablet:hidden">{t("transfer.import.statement")}</HeaderCell>
                <HeaderCell>{t("transfer.import.message")}</HeaderCell>
              </tr>
            </thead>
            <tbody>
              {errors.map(({ statement, line, message }) => (
                <tr key={statement}>
                  <td className={`${CELL} text-right font-mono text-num`}>{formatNumber(line, locale)}</td>
                  <td className={`${CELL} text-right font-mono text-num max-tablet:hidden`}>
                    {formatNumber(statement, locale)}
                  </td>
                  <td className={`${CELL} font-mono wrap-anywhere whitespace-pre-wrap`}>{message}</td>
                </tr>
              ))}
            </tbody>
          </Table>
        </div>
      )}
    </div>
  );
}
