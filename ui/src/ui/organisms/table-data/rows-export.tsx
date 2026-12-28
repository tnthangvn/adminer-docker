import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { ExportFormat, RowCount, TableKind } from "@/client/api/generated/model";
import { formatBytes, formatNumber } from "@/client/format";
import { useErrorText } from "@/client/hooks/use-error-text";
import { useExport } from "@/client/hooks/use-export";
import { useLocale } from "@/client/hooks/use-locale";
import type { TableAddress } from "@/client/paths";
import { requestFilters, splitLines, takesList, type RowFilter } from "@/client/table-data/table-view";
import { CheckboxField } from "@/ui/molecules/checkbox-field";
import { ErrorDetail } from "@/ui/molecules/error-detail";
import { Segmented } from "@/ui/molecules/segmented";
import { EXPORT_FORMATS, hasDataIn } from "@/ui/organisms/export-form/export-request";
import { TransferProgress } from "@/ui/organisms/export-form/transfer-progress";
import { Button } from "@/ui/primitives/button";
import { Popover } from "@/ui/primitives/popover";

type RowsExportProps = { address: TableAddress; kind: TableKind; filters: RowFilter[]; total?: RowCount };

export function RowsExport({ address, kind, filters, total }: RowsExportProps) {
  const { connectionId, database, schema, table } = address;
  const { t } = useTranslation();
  const { locale } = useLocale();
  const errorText = useErrorText();
  const [isOpen, setIsOpen] = useState(false);
  const [format, setFormat] = useState<ExportFormat>("csv");
  const [gzip, setGzip] = useState(false);
  const { isPending, bytes, saved, error, start, cancel, reset } = useExport(connectionId, database);
  const formats = EXPORT_FORMATS.filter((option) => hasDataIn(option, kind));
  const amount = total && { count: total.count, value: formatNumber(total.count, locale) };

  return (
    <Popover
      label={t("data.export.title")}
      open={isOpen}
      onOpenChange={setIsOpen}
      align="end"
      className="w-[320px]"
      trigger={<Button>{t(isPending ? "transfer.export.running" : "data.export.open")}</Button>}
    >
      <form
        className="flex flex-col gap-3 p-3 text-[13px]"
        onSubmit={(event) => {
          event.preventDefault();
          start({
            scope: { schema, tables: [{ name: table, structure: false, data: true }] },
            format,
            gzip,
            dropExisting: false,
            filters: requestFilters(filters),
          });
        }}
      >
        <div className="flex flex-col gap-1.5">
          <p className="font-medium">
            {amount
              ? t(total.exact ? "data.export.rows" : "data.export.aboutRows", amount)
              : t(filters.length > 0 ? "data.export.matching" : "data.export.everyRow")}
          </p>
          {filters.length > 0 && (
            <ul aria-label={t("data.export.filters")} className="flex flex-col gap-0.5 font-mono text-xs">
              {filters.map(({ column, op, value }, index) => (
                <li key={index} className="line-clamp-3 wrap-anywhere">
                  {column ?? t("data.anyColumn")} <span className="text-muted">{t(`data.op.${op}`)}</span>{" "}
                  <span className="text-str">{takesList(op) ? splitLines(value ?? "").join(", ") : value}</span>
                </li>
              ))}
            </ul>
          )}
          <p className="text-xs text-muted">{t("data.export.about")}</p>
        </div>
        <fieldset disabled={isPending} className="flex min-w-0 flex-col gap-3 disabled:opacity-60">
          <legend className="sr-only">{t("transfer.export.options")}</legend>
          <Segmented
            label={t("transfer.export.format")}
            value={format}
            options={formats.map((value) => ({ value, label: value.toUpperCase() }))}
            onChange={(value) => {
              setFormat(value);
              reset();
            }}
          />
          <CheckboxField
            label={t("transfer.export.gzip")}
            checked={gzip}
            onChange={(value) => {
              setGzip(value);
              reset();
            }}
          />
        </fieldset>
        {bytes !== undefined ? (
          <TransferProgress label={t("transfer.export.running")} bytes={bytes} onCancel={cancel} />
        ) : (
          <Button type="submit" variant="primary" disabled={isPending}>
            {t("transfer.export.start")}
          </Button>
        )}
        {saved && (
          <p role="status" className="wrap-anywhere text-ok">
            {t("transfer.export.done", { name: saved.name, size: formatBytes(saved.bytes, locale) })}
          </p>
        )}
        {error && (
          <div role="alert" className="text-xs">
            <p className="font-semibold text-bin">{t("transfer.export.failed")}</p>
            <p>{error.reason ? t(`transfer.export.${error.reason}`) : errorText(error)}</p>
            <ErrorDetail>{error.info?.error?.message}</ErrorDetail>
          </div>
        )}
      </form>
    </Popover>
  );
}
