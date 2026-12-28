import { useTranslation } from "react-i18next";
import { formatNumber } from "@/client/format";
import type { ArchiveReport, ImportNote } from "@/client/api/generated/model";
import type { ImportResult } from "@/client/hooks/use-import";
import { useLocale } from "@/client/hooks/use-locale";
import { ErrorDetail } from "@/ui/molecules/error-detail";
import { ArchiveSummary } from "@/ui/organisms/import-form/archive-summary";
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

  const { statements, failed, errors, elapsedMs, archive } = result;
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
                {archive ? (
                  <HeaderCell>{t("transfer.archive.object")}</HeaderCell>
                ) : (
                  <HeaderCell className="w-20 text-right">{t("transfer.import.line")}</HeaderCell>
                )}
                <HeaderCell className="w-24 text-right max-tablet:hidden">{t("transfer.import.statement")}</HeaderCell>
                <HeaderCell className="whitespace-normal">{t("transfer.import.message")}</HeaderCell>
              </tr>
            </thead>
            <tbody>
              {errors.map(({ statement, line, object, message }) => (
                <tr key={statement}>
                  {archive ? (
                    <td className={`${CELL} min-w-28 font-mono wrap-anywhere`}>{object}</td>
                  ) : (
                    <td className={`${CELL} text-right font-mono text-num`}>{formatNumber(line, locale)}</td>
                  )}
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
      {archive && <ArchiveOutcome report={archive} />}
    </div>
  );
}

function ArchiveOutcome({ report: { contents, notes } }: { report: ArchiveReport }) {
  const { t } = useTranslation();
  return (
    <>
      {notes.length > 0 && (
        <section aria-label={t("transfer.archive.notes")} className="flex flex-col gap-1">
          <h2 className="font-semibold">{t("transfer.archive.notes")}</h2>
          <ul className="flex list-disc flex-col gap-1 pl-5">
            {notes.map((note) => (
              <Note key={`${note.kind} ${note.object}`} note={note} />
            ))}
          </ul>
        </section>
      )}
      <ArchiveSummary contents={contents} />
    </>
  );
}

function Note({ note: { kind, count, object, message } }: { note: ImportNote }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  return (
    <li className="wrap-anywhere">
      {t(`transfer.archive.note.${kind}`, { count, value: formatNumber(count, locale), object })}
      <ErrorDetail>{message}</ErrorDetail>
    </li>
  );
}
