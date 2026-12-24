import { Pin } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { Column } from "@/client/api/generated/model";
import { toggled, type ColumnLayout } from "@/client/table-data/column-layout";
import { matchesName } from "@/client/table-list";
import { Button } from "@/ui/primitives/button";
import { Checkbox } from "@/ui/primitives/checkbox";
import { Input } from "@/ui/primitives/input";
import { cn } from "@/ui/utils";

type ColumnChooserProps = {
  columns: Column[];
  layout: ColumnLayout;
  onChange: (layout: Partial<ColumnLayout>) => void;
};

export function ColumnChooser({ columns, layout, onChange }: ColumnChooserProps) {
  const { t } = useTranslation();
  const [filter, setFilter] = useState("");
  const { hidden, pinned } = layout;
  const shown = columns.filter(({ name }) => !hidden.includes(name));

  return (
    <div className="flex min-h-0 flex-col">
      <div className="p-2">
        <Input
          type="search"
          aria-label={t("data.findColumn")}
          placeholder={t("data.findColumn")}
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
        />
      </div>
      <ul className="max-h-[300px] min-h-0 overflow-auto px-1">
        {columns
          .filter(({ name }) => matchesName(name, filter))
          .map(({ name }) => {
            const isShown = !hidden.includes(name);
            const isPinned = pinned.includes(name);
            return (
              <li key={name} className="flex h-11 items-center rounded-[4px] hover:bg-raise tablet:h-10 desktop:h-7">
                <label className="flex h-full min-w-0 flex-1 cursor-pointer items-center gap-2 px-2.5 font-mono text-xs">
                  <Checkbox
                    checked={isShown}
                    disabled={isShown && shown.length === 1}
                    onChange={() => onChange({ hidden: toggled(hidden, name) })}
                  />
                  <span className="truncate">{name}</span>
                </label>
                <button
                  type="button"
                  aria-pressed={isPinned}
                  aria-label={t("data.pinColumn", { name })}
                  title={t("data.pinColumn", { name })}
                  onClick={() => onChange({ pinned: toggled(pinned, name) })}
                  className="flex h-full w-11 shrink-0 items-center justify-center rounded-[4px] text-wire -outline-offset-2! hover:text-fg aria-pressed:text-here desktop:w-8"
                >
                  <Pin aria-hidden className={cn("size-3.5", isPinned && "fill-current")} />
                </button>
              </li>
            );
          })}
      </ul>
      <div className="flex gap-2 border-t border-edge p-2">
        <Button disabled={hidden.length === 0} onClick={() => onChange({ hidden: [] })}>
          {t("data.showAllColumns")}
        </Button>
        <Button onClick={() => onChange({ hidden: [], pinned: [], widths: {} })}>{t("data.resetColumns")}</Button>
      </div>
    </div>
  );
}
