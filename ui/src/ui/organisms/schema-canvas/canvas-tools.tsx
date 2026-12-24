import { List, Minus, Plus } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { cn } from "@/ui/utils";

const SEGMENT =
  "flex h-11 min-w-11 items-center justify-center rounded-[4px] px-2 text-xs whitespace-nowrap text-muted hover:text-fg aria-pressed:bg-raise aria-pressed:text-fg aria-pressed:shadow-[inset_0_0_0_1px_var(--edge)] tablet:h-9 tablet:px-2.5 desktop:h-7 desktop:min-w-7";

export function PanelButton({ className, ...props }: ComponentProps<"button">) {
  return (
    <button
      type="button"
      className={cn(
        "schema-panel pointer-events-auto flex h-11 min-w-11 shrink-0 items-center justify-center gap-2 px-3 text-xs hover:border-wire desktop:h-9",
        className,
      )}
      {...props}
    />
  );
}

type CanvasToolsProps = {
  search: ReactNode;
  listOpen: boolean;
  allColumns: boolean;
  hasShared: boolean;
  showShared: boolean;
  summary: string;
  onOpenList: () => void;
  onAllColumns: (all: boolean) => void;
  onShowShared: (show: boolean) => void;
};

export function CanvasTools({
  search,
  listOpen,
  allColumns,
  hasShared,
  showShared,
  summary,
  onOpenList,
  onAllColumns,
  onShowShared,
}: CanvasToolsProps) {
  const { t } = useTranslation();
  return (
    <>
      {!listOpen && (
        <div className="pointer-events-auto flex items-center gap-2 max-tablet:w-full">
          {search}
          <PanelButton onClick={onOpenList}>
            <List aria-hidden className="size-4" />
            {t("schema.tableList")}
          </PanelButton>
        </div>
      )}
      <div
        role="group"
        aria-label={t("schema.columnsShown")}
        className="schema-panel pointer-events-auto flex gap-0.5 max-tablet:h-11 max-tablet:items-center tablet:p-[3px]"
      >
        <button type="button" aria-pressed={!allColumns} onClick={() => onAllColumns(false)} className={SEGMENT}>
          {t("schema.keysOnly")}
        </button>
        <button type="button" aria-pressed={allColumns} onClick={() => onAllColumns(true)} className={SEGMENT}>
          {t("schema.allColumns")}
        </button>
      </div>
      {hasShared && (
        <label
          title={t("schema.sharedLinksHint")}
          className="schema-panel pointer-events-auto flex h-11 cursor-pointer items-center gap-1.5 px-2 text-xs tablet:gap-2 tablet:px-3 desktop:h-9"
        >
          <input
            type="checkbox"
            checked={showShared}
            onChange={(event) => onShowShared(event.target.checked)}
            className="size-5 accent-amber desktop:size-3.5"
          />
          {t("schema.sharedLinks")}
        </label>
      )}
      <p className="rounded-[4px] bg-ink px-1.5 py-0.5 text-xs text-muted max-desktop:sr-only">{summary}</p>
    </>
  );
}

type ZoomToolsProps = { percent?: string; onZoom: (factor: number) => void; onShowAll: () => void; className?: string };

export function ZoomTools({ percent, onZoom, onShowAll, className }: ZoomToolsProps) {
  const { t } = useTranslation();
  return (
    <div
      role="group"
      aria-label={t("schema.zoom")}
      className={cn("schema-panel pointer-events-auto flex items-center gap-0.5 p-[3px]", className)}
    >
      <button
        type="button"
        aria-label={t("schema.zoomOut")}
        title={t("schema.zoomOut")}
        onClick={() => onZoom(1 / 1.3)}
        className={SEGMENT}
      >
        <Minus aria-hidden className="size-4 desktop:size-3.5" />
      </button>
      {percent && <span className="w-11 text-center font-mono text-xs">{percent}</span>}
      <button
        type="button"
        aria-label={t("schema.zoomIn")}
        title={t("schema.zoomIn")}
        onClick={() => onZoom(1.3)}
        className={SEGMENT}
      >
        <Plus aria-hidden className="size-4 desktop:size-3.5" />
      </button>
      <button type="button" onClick={onShowAll} className={cn(SEGMENT, "text-fg")}>
        {t("schema.showAll")}
      </button>
    </div>
  );
}
