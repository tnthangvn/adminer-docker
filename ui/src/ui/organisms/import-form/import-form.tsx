import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ArchiveContents, ImportProgress } from "@/client/api/generated/model";
import { formatNumber } from "@/client/format";
import type { ImportRequest, ImportResult } from "@/client/hooks/use-import";
import { useLocale } from "@/client/hooks/use-locale";
import { CheckboxField } from "@/ui/molecules/checkbox-field";
import { ErrorDetail } from "@/ui/molecules/error-detail";
import { Field } from "@/ui/molecules/field";
import { SearchSelect } from "@/ui/molecules/search-select";
import { Segmented } from "@/ui/molecules/segmented";
import { TransferProgress } from "@/ui/organisms/export-form/transfer-progress";
import { ArchiveSummary } from "@/ui/organisms/import-form/archive-summary";
import { FileDrop } from "@/ui/organisms/import-form/file-drop";
import { formatOf, tableNamedLike } from "@/ui/organisms/import-form/import-file";
import { ImportOutcome } from "@/ui/organisms/import-form/import-outcome";
import { Button } from "@/ui/primitives/button";

export type ImportStatus =
  | { state: "idle" }
  | { state: "running"; sentBytes: number }
  | { state: "done"; result: ImportResult; isUndone: boolean }
  | { state: "failed"; message: string; detail?: string | null; progress?: ImportProgress | null };

export type ArchiveStatus =
  | { state: "none" }
  | { state: "reading" }
  | { state: "read"; contents: ArchiveContents }
  | { state: "refused"; message: string; detail?: string | null };

export type ImportFormProps = {
  place: string;
  database: string;
  archive: ArchiveStatus;
  commitsItself?: boolean;
  tables: string[];
  initialTable?: string;
  status: ImportStatus;
  onImport: (request: ImportRequest) => void;
  onCancel: () => void;
  onChoose: (file: File | null) => void;
};

export function ImportForm({
  place,
  database,
  archive,
  commitsItself = false,
  tables,
  initialTable = "",
  status,
  onImport,
  onCancel,
  onChoose,
}: ImportFormProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const count = (value: number) => ({ count: value, value: formatNumber(value, locale) });
  const reasonId = useId();
  const [file, setFile] = useState<File | null>(null);
  const [table, setTable] = useState(initialTable);
  const [header, setHeader] = useState(true);
  const [mode, setMode] = useState<"insert" | "upsert">("insert");
  const [stopOnError, setStopOnError] = useState(true);
  const [transaction, setTransaction] = useState(true);
  const [replace, setReplace] = useState(false);

  const format = file && formatOf(file.name);
  const running = status.state === "running";
  const reason = !file
    ? t("transfer.import.nothingChosen")
    : format !== "sql" && !table
      ? t("transfer.import.tableNeeded")
      : archive.state === "reading"
        ? t("transfer.archive.reading")
        : archive.state === "refused"
          ? t("transfer.archive.refused")
          : null;
  const isArchive = format === "sql" && archive.state === "read";

  const choose = (next: File | null) => {
    setFile(next);
    if (next && !table) setTable(tableNamedLike(next.name, tables));
    setReplace(false);
    onChoose(next);
  };
  const submit = () => {
    if (!file || !format || reason || running) return;
    if (format === "sql") {
      onImport({
        kind: "sql",
        file,
        stopOnError: transaction || stopOnError,
        transaction,
        replace: isArchive && replace,
      });
    } else onImport({ kind: "rows", file, table, format, header, mode });
  };

  return (
    <form
      className="flex max-w-[640px] flex-col gap-4 p-4 tablet:p-5"
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
    >
      <h1 className="text-lg font-semibold wrap-anywhere">{t("transfer.import.title", { name: place })}</h1>
      <FileDrop file={file} disabled={running} onFile={choose} />
      {isArchive && status.state !== "done" && (
        <>
          <ArchiveSummary contents={archive.contents} />
          <div className="flex flex-col gap-1">
            <p>{t("transfer.archive.target", { name: database })}</p>
            <p className="text-xs text-muted">{t("transfer.archive.ignored")}</p>
          </div>
        </>
      )}
      {format === "sql" && archive.state === "refused" && (
        <div role="alert">
          <p className="text-bin">{archive.message}</p>
          <ErrorDetail>{archive.detail}</ErrorDetail>
        </div>
      )}
      {format === "sql" && (
        <fieldset disabled={running} className="flex min-w-0 flex-col gap-2 disabled:opacity-60">
          <legend className="sr-only">{t("transfer.import.title", { name: place })}</legend>
          <CheckboxField
            label={t("transfer.import.transaction")}
            hint={t(commitsItself ? "transfer.import.transactionHintMostly" : "transfer.import.transactionHint")}
            checked={transaction}
            onChange={setTransaction}
          />
          {!transaction && (
            <CheckboxField label={t("transfer.import.stopOnError")} checked={stopOnError} onChange={setStopOnError} />
          )}
          {isArchive && (
            <CheckboxField
              label={t("transfer.archive.replace")}
              hint={t("transfer.archive.replaceHint")}
              checked={replace}
              onChange={setReplace}
            />
          )}
          {isArchive && replace && (
            <p role="alert" className="rounded-[7px] border border-bin px-3 py-2 text-bin">
              {t("transfer.archive.replaceWarning", { name: database })}
              {!transaction && ` ${t("transfer.archive.replaceNoUndo")}`}
            </p>
          )}
        </fieldset>
      )}
      {(format === "csv" || format === "tsv") && (
        <fieldset disabled={running} className="flex min-w-0 flex-col gap-3 disabled:opacity-60">
          <legend className="sr-only">{t("transfer.import.title", { name: place })}</legend>
          <Field label={t("transfer.import.table")}>
            {(control) => (
              <SearchSelect
                {...control}
                value={table}
                options={[
                  { value: "", label: t("transfer.import.chooseTable") },
                  ...tables.map((name) => ({ value: name, label: name })),
                ]}
                onChange={setTable}
              />
            )}
          </Field>
          <CheckboxField label={t("transfer.import.header")} checked={header} onChange={setHeader} />
          <div className="flex flex-col gap-1.5">
            <span aria-hidden className="text-xs text-muted">
              {t("transfer.import.mode")}
            </span>
            <Segmented
              label={t("transfer.import.mode")}
              value={mode}
              options={(["insert", "upsert"] as const).map((value) => ({
                value,
                label: t(`transfer.import.${value}`),
              }))}
              onChange={setMode}
            />
          </div>
        </fieldset>
      )}
      {status.state === "running" ? (
        <TransferProgress
          label={t("transfer.import.running", { name: file?.name ?? "" })}
          bytes={status.sentBytes}
          totalBytes={file?.size}
          onCancel={onCancel}
        />
      ) : (
        <div className="flex flex-wrap items-center gap-3">
          <Button
            type="submit"
            variant="primary"
            disabled={reason !== null}
            aria-describedby={reason ? reasonId : undefined}
            className="max-tablet:w-full"
          >
            {t("transfer.import.start")}
          </Button>
          {reason && (
            <p id={reasonId} className="text-xs text-muted">
              {reason}
            </p>
          )}
        </div>
      )}
      {status.state === "done" && (
        <ImportOutcome result={status.result} isUndone={status.isUndone} commitsItself={commitsItself} />
      )}
      {status.state === "failed" && (
        <div role="alert">
          <p className="font-semibold text-bin">{t("transfer.import.failed")}</p>
          <p>{status.message}</p>
          {status.progress && (
            <p>
              {t("transfer.import.ranBefore", count(status.progress.statements))}{" "}
              {status.progress.saved > 0
                ? t("transfer.import.saved", count(status.progress.saved))
                : t("transfer.import.savedNothing")}
            </p>
          )}
          <ErrorDetail>{status.detail}</ErrorDetail>
        </div>
      )}
    </form>
  );
}
