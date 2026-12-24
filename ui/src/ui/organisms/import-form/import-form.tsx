import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckboxField } from "@/ui/molecules/checkbox-field";
import { ErrorDetail } from "@/ui/molecules/error-detail";
import { Field } from "@/ui/molecules/field";
import { Segmented } from "@/ui/molecules/segmented";
import { TransferProgress } from "@/ui/organisms/export-form/transfer-progress";
import { FileDrop } from "@/ui/organisms/import-form/file-drop";
import { formatOf, tableNamedLike } from "@/ui/organisms/import-form/import-file";
import { ImportOutcome, type ImportResult } from "@/ui/organisms/import-form/import-outcome";
import { Button } from "@/ui/primitives/button";
import { Select } from "@/ui/primitives/select";

export type ImportRequest =
  | { kind: "sql"; file: File; stopOnError: boolean; transaction: boolean }
  | {
      kind: "rows";
      file: File;
      table: string;
      format: "csv" | "tsv";
      header: boolean;
      mode: "insert" | "upsert";
    };

export type ImportStatus =
  | { state: "idle" }
  | { state: "running"; sentBytes: number; cancelling: boolean }
  | { state: "done"; result: ImportResult }
  | { state: "failed"; message: string; detail?: string | null };

export type ImportFormProps = {
  schema: string;
  tables: string[];
  initialTable?: string;
  status: ImportStatus;
  onImport: (request: ImportRequest) => void;
  onCancel: () => void;
  onReset: () => void;
};

export function ImportForm({
  schema,
  tables,
  initialTable = "",
  status,
  onImport,
  onCancel,
  onReset,
}: ImportFormProps) {
  const { t } = useTranslation();
  const reasonId = useId();
  const [file, setFile] = useState<File | null>(null);
  const [table, setTable] = useState(initialTable);
  const [header, setHeader] = useState(true);
  const [mode, setMode] = useState<"insert" | "upsert">("insert");
  const [stopOnError, setStopOnError] = useState(true);
  const [transaction, setTransaction] = useState(true);

  const format = file && formatOf(file.name);
  const running = status.state === "running";
  const reason = !file
    ? t("transfer.import.nothingChosen")
    : format !== "sql" && !table
      ? t("transfer.import.tableNeeded")
      : null;

  const choose = (next: File | null) => {
    setFile(next);
    if (next && !table) setTable(tableNamedLike(next.name, tables));
    onReset();
  };
  const submit = () => {
    if (!file || !format || reason || running) return;
    if (format === "sql") onImport({ kind: "sql", file, stopOnError: transaction || stopOnError, transaction });
    else onImport({ kind: "rows", file, table, format, header, mode });
  };

  return (
    <form
      className="flex max-w-[640px] flex-col gap-4 p-4 tablet:p-5"
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
    >
      <h1 className="text-lg font-semibold wrap-anywhere">{t("transfer.import.title", { schema })}</h1>
      <FileDrop file={file} disabled={running} onFile={choose} />
      {format === "sql" && (
        <fieldset disabled={running} className="flex min-w-0 flex-col gap-2 disabled:opacity-60">
          <legend className="sr-only">{t("transfer.import.title", { schema })}</legend>
          <CheckboxField
            label={t("transfer.import.transaction")}
            hint={t("transfer.import.transactionHint")}
            checked={transaction}
            onChange={setTransaction}
          />
          {!transaction && (
            <CheckboxField label={t("transfer.import.stopOnError")} checked={stopOnError} onChange={setStopOnError} />
          )}
        </fieldset>
      )}
      {(format === "csv" || format === "tsv") && (
        <fieldset disabled={running} className="flex min-w-0 flex-col gap-3 disabled:opacity-60">
          <legend className="sr-only">{t("transfer.import.title", { schema })}</legend>
          <Field label={t("transfer.import.table")}>
            {(control) => (
              <Select {...control} value={table} onChange={(event) => setTable(event.target.value)}>
                <option value="">{t("transfer.import.chooseTable")}</option>
                {tables.map((name) => (
                  <option key={name}>{name}</option>
                ))}
              </Select>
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
          cancelling={status.cancelling}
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
      {status.state === "done" && <ImportOutcome result={status.result} />}
      {status.state === "failed" && (
        <div role="alert">
          <p className="font-semibold text-bin">{t("transfer.import.failed")}</p>
          <p>{status.message}</p>
          <ErrorDetail>{status.detail}</ErrorDetail>
        </div>
      )}
    </form>
  );
}
