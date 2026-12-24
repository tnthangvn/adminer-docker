import { ChevronLeft, ChevronRight } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { RowCount } from "@/client/api/generated/model";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import type { CopyFormat } from "@/client/table-data/copy-rows";
import { Button } from "@/ui/primitives/button";
import { Menu, MenuItem } from "@/ui/primitives/menu";

const COPY_FORMATS: { format: CopyFormat; label: string }[] = [
  { format: "csv", label: "CSV" },
  { format: "json", label: "JSON" },
  { format: "insert", label: "INSERT" },
];

type RowsFooterProps = {
  page: number;
  offset: number;
  rowCount: number;
  hasMore: boolean;
  total?: RowCount;
  selectedCount: number;
  canChange: boolean;
  isCopying: boolean;
  notice?: string;
  onPage: (page: number) => void;
  onCopy: (format: CopyFormat) => void;
  onEdit: () => void;
  onDelete: () => void;
  onClear: () => void;
};

export function RowsFooter(props: RowsFooterProps) {
  const { page, offset, rowCount, hasMore, total, selectedCount, canChange, isCopying, notice } = props;
  const { onPage, onCopy, onEdit, onDelete, onClear } = props;
  const { t } = useTranslation();
  const { locale } = useLocale();
  const number = (value: number) => formatNumber(value, locale);
  const range = `${number(offset + 1)}–${number(offset + rowCount)}`;

  return (
    <div className="flex min-h-[50px] shrink-0 items-center gap-2 border-t border-edge bg-panel px-4 py-2 text-xs max-tablet:overflow-x-auto max-tablet:[scrollbar-width:none] tablet:px-5">
      {selectedCount > 0 ? (
        <>
          <span className="mr-2 shrink-0 font-medium text-here">
            {t("data.selected", { count: selectedCount, value: number(selectedCount) })}
          </span>
          <Menu
            trigger={
              <Button disabled={isCopying} className="shrink-0">
                {t("data.copy")}
              </Button>
            }
          >
            {COPY_FORMATS.map(({ format, label }) => (
              <MenuItem key={format} onSelect={() => onCopy(format)}>
                {label}
              </MenuItem>
            ))}
          </Menu>
          {canChange && (
            <Button className="shrink-0" onClick={onEdit}>
              {t("data.editSelected")}
            </Button>
          )}
          <Button variant="link" className="shrink-0" onClick={onClear}>
            {t("data.clearSelection")}
          </Button>
          <Notice>{notice}</Notice>
          {canChange && (
            <Button className="ml-auto shrink-0 text-bin" onClick={onDelete}>
              {t("data.delete")}
            </Button>
          )}
        </>
      ) : (
        <>
          <span className="shrink-0 text-muted">
            {rowCount === 0
              ? t("data.noRows")
              : total
                ? t(total.exact ? "data.rangeOf" : "data.rangeOfAbout", { range, total: number(total.count) })
                : t("data.range", { range })}
          </span>
          <Notice>{notice}</Notice>
          <Button
            className="ml-auto shrink-0"
            aria-label={t("data.previousPage")}
            disabled={page === 1}
            onClick={() => onPage(page - 1)}
          >
            <ChevronLeft aria-hidden className="size-3.5" />
          </Button>
          <span className="shrink-0 text-muted">{t("data.page", { value: number(page) })}</span>
          <Button
            className="shrink-0"
            aria-label={t("data.nextPage")}
            disabled={!hasMore}
            onClick={() => onPage(page + 1)}
          >
            <ChevronRight aria-hidden className="size-3.5" />
          </Button>
        </>
      )}
    </div>
  );
}

function Notice({ children }: { children?: string }) {
  return (
    <span role="status" className="shrink-0 text-ok">
      {children}
    </span>
  );
}
