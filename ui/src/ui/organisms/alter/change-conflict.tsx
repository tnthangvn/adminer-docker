import { useTranslation } from "react-i18next";
import type { Conflict } from "@/client/hooks/use-table-change";
import { Button } from "@/ui/primitives/button";

export function ChangeConflict({ conflict, onReload }: { conflict: Conflict; onReload: () => void }) {
  const { t } = useTranslation();
  const { added = [], removed = [], changed = [] } = conflict.difference ?? {};
  const lines = [
    added.length > 0 && t("alter.added", { names: added.join(", ") }),
    removed.length > 0 && t("alter.removed", { names: removed.join(", ") }),
    changed.length > 0 && t("alter.edited", { names: changed.join(", ") }),
  ].filter(Boolean);

  return (
    <div role="alert" className="flex max-w-[80ch] flex-col items-start gap-1.5">
      <p className="font-semibold text-bin">{t("alter.changedTitle")}</p>
      <ul className="flex flex-col gap-0.5 font-mono text-xs wrap-anywhere">
        {(lines.length > 0 ? lines : [t("alter.otherChange")]).map((line) => (
          <li key={String(line)}>{line}</li>
        ))}
      </ul>
      <p className="text-xs text-muted">{t("alter.changedText")}</p>
      <Button autoFocus onClick={onReload}>
        {t("alter.reload")}
      </Button>
    </div>
  );
}
