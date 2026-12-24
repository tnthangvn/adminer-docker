import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { formatBytes, formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { CheckboxField } from "@/ui/molecules/checkbox-field";
import { EmptyState } from "@/ui/molecules/empty-state";
import { ErrorDetail } from "@/ui/molecules/error-detail";
import { Segmented } from "@/ui/molecules/segmented";
import {
  buildExportRequest,
  EXPORT_FORMATS,
  type ExportChoice,
  type ExportRequest,
  type ExportTable,
  isZip,
} from "@/ui/organisms/export-form/export-request";
import { ExportTables } from "@/ui/organisms/export-form/export-tables";
import { TransferProgress } from "@/ui/organisms/export-form/transfer-progress";
import { Button } from "@/ui/primitives/button";

export type ExportStatus =
  | { state: "idle" }
  | { state: "running"; bytes: number; cancelling: boolean }
  | { state: "done"; fileName: string; bytes: number }
  | { state: "failed"; message: string; detail?: string | null };

export type ExportFormProps = {
  schema: string;
  tables: ExportTable[];
  initialTables?: string[];
  status: ExportStatus;
  onExport: (request: ExportRequest) => void;
  onCancel: () => void;
};

export function ExportForm({ schema, tables, initialTables, status, onExport, onCancel }: ExportFormProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const reasonId = useId();
  const [choice, setChoice] = useState<ExportChoice>(() => {
    const names = new Set(initialTables ?? tables.map(({ name }) => name));
    return { structure: names, data: names, format: "sql", gzip: false, dropExisting: false };
  });

  if (tables.length === 0) {
    return (
      <div className="p-4 tablet:p-5">
        <EmptyState title={t("transfer.export.empty")}>{t("transfer.export.emptyHint")}</EmptyState>
      </div>
    );
  }

  const request = buildExportRequest(schema, tables, choice);
  const count = request.scope.tables.length;
  const zip = isZip(choice.format, count);
  const running = status.state === "running";

  const choose = (column: "structure" | "data", names: string[], isChosen: boolean) => {
    const next = new Set(choice[column]);
    for (const name of names) {
      if (isChosen) next.add(name);
      else next.delete(name);
    }
    setChoice({ ...choice, [column]: next });
  };

  return (
    <form
      className="flex max-w-[1100px] flex-col gap-5 p-4 tablet:p-5 desktop:flex-row desktop:items-start desktop:gap-8"
      onSubmit={(event) => {
        event.preventDefault();
        if (count > 0 && !running) onExport(request);
      }}
    >
      <div className="flex min-w-0 flex-1 flex-col gap-3">
        <h1 className="text-lg font-semibold wrap-anywhere">{t("transfer.export.title", { schema })}</h1>
        <fieldset disabled={running} className="min-w-0 disabled:opacity-60">
          <legend className="sr-only">{t("transfer.export.tables")}</legend>
          <ExportTables tables={tables} format={choice.format} chosen={choice} onChoose={choose} />
        </fieldset>
      </div>
      <div className="flex flex-col gap-4 desktop:w-[300px] desktop:pt-10">
        <fieldset disabled={running} className="flex min-w-0 flex-col gap-3 disabled:opacity-60">
          <legend className="sr-only">{t("transfer.export.options")}</legend>
          <div className="flex flex-col gap-1.5">
            <span aria-hidden className="text-xs text-muted">
              {t("transfer.export.format")}
            </span>
            <Segmented
              label={t("transfer.export.format")}
              value={choice.format}
              options={EXPORT_FORMATS.map((format) => ({ value: format, label: format.toUpperCase() }))}
              onChange={(format) => setChoice({ ...choice, format })}
            />
          </div>
          {zip ? (
            <p className="text-xs text-muted">{t("transfer.export.zip")}</p>
          ) : (
            <CheckboxField
              label={t("transfer.export.gzip")}
              checked={choice.gzip}
              onChange={(gzip) => setChoice({ ...choice, gzip })}
            />
          )}
          {choice.format === "sql" && (
            <CheckboxField
              label={t("transfer.export.dropExisting")}
              hint={t("transfer.export.dropExistingHint")}
              checked={choice.dropExisting}
              onChange={(dropExisting) => setChoice({ ...choice, dropExisting })}
            />
          )}
        </fieldset>
        {status.state === "running" ? (
          <TransferProgress
            label={t("transfer.export.running")}
            bytes={status.bytes}
            cancelling={status.cancelling}
            onCancel={onCancel}
          />
        ) : (
          <div className="flex flex-col gap-2">
            <Button type="submit" variant="primary" disabled={count === 0} aria-describedby={reasonId}>
              {t("transfer.export.start")}
            </Button>
            <p id={reasonId} className="text-xs text-muted">
              {count === 0
                ? t("transfer.export.nothingChosen")
                : t("transfer.export.chosen", { count, value: formatNumber(count, locale) })}
            </p>
          </div>
        )}
        <div role="status">
          {status.state === "done" && (
            <p className="wrap-anywhere text-ok">
              {t("transfer.export.done", { name: status.fileName, size: formatBytes(status.bytes, locale) })}
            </p>
          )}
        </div>
        {status.state === "failed" && (
          <div role="alert">
            <p className="font-semibold text-bin">{t("transfer.export.failed")}</p>
            <p>{status.message}</p>
            <ErrorDetail>{status.detail}</ErrorDetail>
          </div>
        )}
      </div>
    </form>
  );
}
