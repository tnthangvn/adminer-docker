import { Download } from "lucide-react";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Cell, ResultColumn, StatementResult } from "@/client/api/generated/model";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { type ResultFormat, writeResult } from "@/client/sql/results";
import { guessWidth } from "@/client/table-data/column-layout";
import { downloadBlob } from "@/client/transfer/save-file";
import { writeClipboard } from "@/client/write-clipboard";
import { DataGrid } from "@/ui/organisms/data-grid/data-grid";
import { Button } from "@/ui/primitives/button";
import { Menu, MenuItem, MenuSeparator } from "@/ui/primitives/menu";
import { cn } from "@/ui/utils";

const SHOWN_CHARACTERS = 200;
const PREVIEW_CHARACTERS = 500;
const MIN_ROWS_IN_VIEW = 4;
const ROW_HEIGHT = 34;
const TYPES = { csv: "text/csv;charset=utf-8", json: "application/json" };

const shortened = (cell: Cell | null) =>
  cell && cell.text.length > SHOWN_CHARACTERS ? { text: cell.text.slice(0, SHOWN_CHARACTERS), truncated: true } : cell;

type StatementCardProps = {
  result: StatementResult;
  columns: ResultColumn[];
  number: number;
  isOnly: boolean;
  openRow?: number;
  onOpenRow: (row: number) => void;
};

export function StatementCard({ result, columns, number, isOnly, openRow, onOpenRow }: StatementCardProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const [widths, setWidths] = useState<Record<string, number>>({});
  const [notice, setNotice] = useState<string>();
  const { sql, error, rows, affected, truncated, elapsedMs, notices } = result;
  const title = t("query.result.title", { number });

  const shownRows = useMemo(() => rows?.map((row) => row.map(shortened)) ?? [], [rows]);
  const gridColumns = useMemo(
    () =>
      columns.map(({ name, kind, type }, index) => ({
        index,
        name,
        kind,
        detail: type,
        width: widths[name] ?? guessWidth(name, index, shownRows),
      })),
    [columns, shownRows, widths],
  );

  const count = (value: number) => ({ count: value, value: formatNumber(value, locale) });
  const facts = [
    rows && t(truncated ? "query.result.cut" : "query.result.rows", count(rows.length)),
    affected != null && t("query.result.affected", count(affected)),
    !rows && affected == null && !error && t("query.result.done"),
    elapsedMs < 1000
      ? t("query.result.milliseconds", { value: formatNumber(elapsedMs, locale) })
      : t("query.result.seconds", { value: formatNumber(elapsedMs / 1000, locale, 1) }),
  ].filter(Boolean);

  const save = async (format: ResultFormat, isCopy: boolean) => {
    if (!rows) return;
    const text = writeResult(format, { columns: result.columns ?? [], rows });
    const cut = rows.some((row) => row.some((cell) => cell?.truncated)) ? ` ${t("query.result.cutValues")}` : "";
    if (!isCopy) {
      downloadBlob(`result-${number}.${format}`, new Blob([text], { type: TYPES[format] }));
      return setNotice(cut.trim());
    }
    try {
      await writeClipboard(text);
      setNotice(`${t("data.copied", count(rows.length))}.${cut}`);
    } catch {
      setNotice(t("data.copyFailed"));
    }
  };

  return (
    <section
      aria-label={title}
      className={cn(
        "flex flex-col gap-2",
        isOnly ? "min-h-0" : "shrink-0 [contain-intrinsic-height:auto_80px] [content-visibility:auto]",
      )}
    >
      {!isOnly && (
        <p className="line-clamp-2 shrink-0 font-mono text-xs wrap-anywhere text-muted">
          {sql.slice(0, PREVIEW_CHARACTERS).replace(/\s+/g, " ")}
        </p>
      )}
      <div className="flex min-h-7 shrink-0 flex-wrap items-center gap-x-4 gap-y-1 text-xs">
        {facts.map((fact, index) => (
          <span key={index} className={index === 0 && !error ? "font-medium" : "text-muted"}>
            {fact}
          </span>
        ))}
        {rows && rows.length > 0 && (
          <Menu
            trigger={
              <Button variant="link">
                <Download aria-hidden className="size-3.5" />
                {t("query.result.save")}
              </Button>
            }
          >
            <MenuItem onSelect={() => void save("csv", true)}>{t("query.result.copyCsv")}</MenuItem>
            <MenuItem onSelect={() => void save("json", true)}>{t("query.result.copyJson")}</MenuItem>
            <MenuSeparator />
            <MenuItem onSelect={() => void save("csv", false)}>{t("query.result.downloadCsv")}</MenuItem>
            <MenuItem onSelect={() => void save("json", false)}>{t("query.result.downloadJson")}</MenuItem>
          </Menu>
        )}
        <span role="status" className="text-muted">
          {notice}
        </span>
      </div>
      {error && (
        <div role="alert" className="shrink-0 font-mono text-xs wrap-anywhere whitespace-pre-wrap">
          <p className="text-bin">{error.message}</p>
          {error.hint && <p className="mt-1 text-muted">{error.hint}</p>}
        </div>
      )}
      {notices.length > 0 && (
        <ul
          aria-label={t("query.result.notices")}
          className="max-h-32 shrink-0 overflow-auto font-mono text-xs wrap-anywhere whitespace-pre-wrap text-muted"
        >
          {notices.map((text, index) => (
            <li key={index}>{text}</li>
          ))}
        </ul>
      )}
      {rows && rows.length > 0 && columns.length > 0 && (
        <div
          style={{ minHeight: Math.min(rows.length + 1, MIN_ROWS_IN_VIEW) * ROW_HEIGHT }}
          className={cn(
            "flex flex-col overflow-hidden rounded-[7px] border border-edge",
            !isOnly && "max-h-[min(50dvh,480px)]",
          )}
        >
          <DataGrid
            label={title}
            columns={gridColumns}
            rows={shownRows}
            activeRow={openRow}
            onResize={(name, width) => setWidths({ ...widths, [name]: width })}
            onOpenRow={onOpenRow}
          />
        </div>
      )}
    </section>
  );
}
