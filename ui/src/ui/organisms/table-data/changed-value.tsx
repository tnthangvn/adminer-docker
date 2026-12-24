import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { FieldDraft } from "@/client/table-data/row-draft";
import { Button } from "@/ui/primitives/button";

type ChangedValueProps = {
  latest: FieldDraft;
  isNext?: boolean;
  isPending?: boolean;
  onKeepMine: () => void;
  onTakeLatest: () => void;
};

export function ChangedValue({ latest, isNext = false, isPending, onKeepMine, onTakeLatest }: ChangedValueProps) {
  const { t } = useTranslation();
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (isNext) box.current?.focus();
  }, [isNext]);

  return (
    <div
      ref={box}
      role="alert"
      tabIndex={-1}
      className="scroll-m-3 flex flex-col gap-2 rounded-[5px] border border-amber bg-ink p-2.5 text-xs"
    >
      <p>{t("data.changedNow")}</p>
      <p className="max-h-32 overflow-auto font-mono wrap-anywhere whitespace-pre-wrap">
        {latest.kind === "value" ? latest.text : <span className="text-muted italic">NULL</span>}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button disabled={isPending} onClick={onKeepMine}>
          {t("data.keepMine")}
        </Button>
        <Button disabled={isPending} onClick={onTakeLatest}>
          {t("data.takeLatest")}
        </Button>
      </div>
    </div>
  );
}
