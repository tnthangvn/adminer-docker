import { type ReactNode, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ExportRequest, ExportScope } from "@/client/api/generated/model";
import { formatBytes, formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { CheckboxField } from "@/ui/molecules/checkbox-field";
import { EmptyState } from "@/ui/molecules/empty-state";
import { ErrorDetail } from "@/ui/molecules/error-detail";
import { Segmented } from "@/ui/molecules/segmented";
import {
  buildExportRequest,
  buildExportScope,
  chosenTables,
  EXPORT_FORMATS,
  type ExportChoice,
  type ExportTable,
  FORMATS_WITH_DUMP,
  hasStructureIn,
  isZip,
  reachesFor,
  withFormat,
} from "@/ui/organisms/export-form/export-request";
import { ExportTables } from "@/ui/organisms/export-form/export-tables";
import { TransferProgress } from "@/ui/organisms/export-form/transfer-progress";
import { Button } from "@/ui/primitives/button";

export type ExportStatus =
  | { state: "idle" }
  | { state: "running"; bytes: number }
  | { state: "done"; fileName: string; bytes: number }
  | { state: "failed"; message: string; detail?: string | null };

export type ExportFormProps = {
  schema: string;
  place: string;
  database: string;
  hasSchemas: boolean;
  tables: ExportTable[];
  initialTables?: string[];
  status: ExportStatus;
  dumpNotes?: (scope: ExportScope) => ReactNode;
  onExport: (request: ExportRequest) => void;
  onCancel: () => void;
  onEdit: () => void;
};

export function ExportForm({
  schema,
  place,
  database,
  hasSchemas,
  tables,
  initialTables,
  status,
  dumpNotes,
  onExport,
  onCancel,
  onEdit,
}: ExportFormProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const reasonId = useId();
  const [choice, setChoice] = useState<ExportChoice>(() => {
    const names = new Set(initialTables ?? tables.map(({ name }) => name));
    return {
      reach: initialTables ? "chosen" : "everything",
      structure: names,
      data: names,
      format: "sql",
      gzip: false,
      dropExisting: false,
    };
  });

  const { reach, format } = choice;
  const count = chosenTables(tables, choice).length;
  const canStart = reach !== "chosen" || count > 0;
  const reaches = reachesFor(format);
  const zip = isZip(choice, count);
  const running = status.state === "running";

  const change = (next: ExportChoice) => {
    setChoice(next);
    onEdit();
  };
  const choose = (column: "structure" | "data", names: string[], isChosen: boolean) => {
    const next = new Set(choice[column]);
    for (const name of names) {
      if (isChosen) next.add(name);
      else next.delete(name);
    }
    change({ ...choice, [column]: next });
  };

  return (
    <form
      className="flex max-w-[1100px] flex-col gap-5 p-4 tablet:p-5 desktop:flex-row desktop:items-start desktop:gap-8"
      onSubmit={(event) => {
        event.preventDefault();
        if (canStart && !running) onExport(buildExportRequest(schema, tables, choice));
      }}
    >
      <div className="flex min-w-0 flex-1 flex-col gap-3">
        <h1 className="text-lg font-semibold wrap-anywhere">
          {t("transfer.export.title", { name: reach === "database" ? database : place })}
        </h1>
        <fieldset disabled={running} className="flex min-w-0 flex-col gap-3 disabled:opacity-60">
          <legend className="sr-only">{t("transfer.export.scope")}</legend>
          <div className={reaches.length > 2 ? "tablet:w-[440px]" : "tablet:w-[320px]"}>
            <Segmented
              label={t("transfer.export.scope")}
              value={reach}
              options={reaches.map((value) => ({
                value,
                label: t(
                  value === "everything" && !hasSchemas
                    ? "transfer.export.everythingDatabase"
                    : `transfer.export.${value}`,
                ),
              }))}
              onChange={(value) => change({ ...choice, reach: value })}
            />
          </div>
          {reach !== "chosen" ? (
            <p className="max-w-[60ch] text-muted">
              {t(
                reach === "database"
                  ? "transfer.export.databaseHint"
                  : !hasStructureIn(format)
                    ? "transfer.export.everyTableHint"
                    : hasSchemas
                      ? "transfer.export.everythingHint"
                      : "transfer.export.everythingDatabaseHint",
              )}
            </p>
          ) : tables.length === 0 ? (
            <EmptyState title={t("transfer.export.empty")}>{t("transfer.export.emptyHint")}</EmptyState>
          ) : (
            <ExportTables tables={tables} format={format} chosen={choice} onChoose={choose} />
          )}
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
              value={format}
              options={(dumpNotes ? FORMATS_WITH_DUMP : EXPORT_FORMATS).map((value) => ({
                value,
                label: value.toUpperCase(),
              }))}
              onChange={(value) => change(withFormat(choice, value))}
            />
          </div>
          {zip && (
            <p className="text-xs text-muted">
              {t(reach === "chosen" ? "transfer.export.zip" : "transfer.export.zipAll")}
            </p>
          )}
          {format === "dump" && <p className="text-xs text-muted">{t("transfer.export.dump.about")}</p>}
          {!zip && format !== "dump" && (
            <CheckboxField
              label={t("transfer.export.gzip")}
              checked={choice.gzip}
              onChange={(gzip) => change({ ...choice, gzip })}
            />
          )}
          {format === "sql" && (
            <>
              <CheckboxField
                label={t("transfer.export.dropExisting")}
                hint={t("transfer.export.dropExistingHint")}
                checked={choice.dropExisting}
                onChange={(dropExisting) => change({ ...choice, dropExisting })}
              />
              <p className="text-xs text-muted">
                {t(hasSchemas ? "transfer.export.leftOut" : "transfer.export.leftOutDatabase")}
              </p>
            </>
          )}
        </fieldset>
        {format === "dump" && dumpNotes?.(buildExportScope(schema, tables, choice))}
        {status.state === "running" ? (
          <TransferProgress label={t("transfer.export.running")} bytes={status.bytes} onCancel={onCancel} />
        ) : (
          <div className="flex flex-col gap-2">
            <Button
              type="submit"
              variant="primary"
              disabled={!canStart}
              aria-describedby={reach === "chosen" ? reasonId : undefined}
            >
              {t("transfer.export.start")}
            </Button>
            {reach === "chosen" && (
              <p id={reasonId} className="text-xs text-muted">
                {count === 0
                  ? t("transfer.export.nothingChosen")
                  : t("transfer.export.chosen", { count, value: formatNumber(count, locale) })}
              </p>
            )}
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
