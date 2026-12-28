import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocale } from "@/client/hooks/use-locale";
import type { HistoryEntry } from "@/client/sql/saved-sql";
import { AlertDialog, AlertDialogCancel } from "@/ui/primitives/alert-dialog";
import { Button } from "@/ui/primitives/button";

const PREVIEW_LENGTH = 200;

type SqlHistoryProps = {
  entries: HistoryEntry[];
  isServerLevel?: boolean;
  onUse: (sql: string) => void;
  onClear: () => void;
};

export function SqlHistory({ entries, isServerLevel, onUse, onClear }: SqlHistoryProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const [isClearing, setIsClearing] = useState(false);
  const when = new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" });

  return (
    <aside
      aria-label={t("query.history.title")}
      className="flex min-h-0 shrink-0 flex-col border-t border-edge bg-panel max-desktop:max-h-44 desktop:w-[280px] desktop:border-t-0 desktop:border-l"
    >
      <div className="flex min-h-11 shrink-0 items-center justify-between pr-3 pl-4">
        <h2 className="text-xs font-semibold">{t("query.history.title")}</h2>
        {entries.length > 0 && (
          <Button variant="link" onClick={() => setIsClearing(true)}>
            {t("query.history.clear")}
          </Button>
        )}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto pb-3 [scrollbar-width:thin]">
        <p className="px-4 pb-2 text-xs text-muted">
          {t(entries.length ? "query.history.private" : "query.history.empty")}
        </p>
        <ul>
          {entries.map(({ sql, ranAt }) => (
            <li key={sql} className="[contain-intrinsic-height:auto_64px] [content-visibility:auto]">
              <button
                type="button"
                title={t("query.history.use")}
                onClick={() => onUse(sql)}
                className="block w-full px-4 py-2 text-left text-xs -outline-offset-2! hover:bg-raise max-desktop:min-h-11"
              >
                <span className="line-clamp-2 font-mono wrap-anywhere">
                  {sql.trim().replace(/\s+/g, " ").slice(0, PREVIEW_LENGTH)}
                </span>
                <span className="text-muted">{when.format(ranAt)}</span>
              </button>
            </li>
          ))}
        </ul>
      </div>
      {isClearing && (
        <AlertDialog
          title={t(isServerLevel ? "query.history.clearServerTitle" : "query.history.clearTitle")}
          description={t("query.history.clearHint")}
          onCancel={() => setIsClearing(false)}
        >
          <div className="flex flex-wrap justify-end gap-2">
            <AlertDialogCancel asChild>
              <Button>{t("query.history.keep")}</Button>
            </AlertDialogCancel>
            <Button
              variant="primary"
              onClick={() => {
                onClear();
                setIsClearing(false);
              }}
            >
              {t("query.history.clear")}
            </Button>
          </div>
        </AlertDialog>
      )}
    </aside>
  );
}
