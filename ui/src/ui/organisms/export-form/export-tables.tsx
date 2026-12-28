import { useVirtualizer } from "@tanstack/react-virtual";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { ExportFormat } from "@/client/api/generated/model";
import { matchesName } from "@/client/table-list";
import { type ExportTable, hasDataIn, hasStructureIn } from "@/ui/organisms/export-form/export-request";
import { Input } from "@/ui/primitives/input";
import { cn } from "@/ui/utils";

const ROW = "grid items-center gap-x-2 border-b border-rule pr-2 pl-4";
const ROW_ESTIMATE = 36;

type Column = "structure" | "data";

type ExportTablesProps = {
  tables: ExportTable[];
  format: ExportFormat;
  chosen: Record<Column, ReadonlySet<string>>;
  onChoose: (column: Column, names: string[], isChosen: boolean) => void;
};

export function ExportTables({ tables, format, chosen, onChoose }: ExportTablesProps) {
  const { t } = useTranslation();
  const [filter, setFilter] = useState("");
  const [scrollElement, setScrollElement] = useState<HTMLDivElement | null>(null);
  const shown = tables.filter(({ name }) => matchesName(name, filter));
  const columns: Column[] = hasStructureIn(format) ? ["structure", "data"] : ["data"];
  const layout = cn(ROW, columns.length > 1 ? "grid-cols-[minmax(0,1fr)_84px_84px]" : "grid-cols-[minmax(0,1fr)_84px]");
  const rows = useVirtualizer({
    count: shown.length,
    getScrollElement: () => scrollElement,
    estimateSize: () => ROW_ESTIMATE,
    getItemKey: (index) => shown[index]!.name,
    overscan: 12,
  });

  const available = (column: Column, table: ExportTable) => column === "structure" || hasDataIn(format, table.kind);
  const namesFor = (column: Column) => shown.filter((table) => available(column, table)).map(({ name }) => name);

  return (
    <div className="flex flex-col gap-2">
      <Input
        type="search"
        aria-label={t("transfer.export.filter")}
        placeholder={t("transfer.export.filter")}
        value={filter}
        onChange={(event) => setFilter(event.target.value)}
        className="tablet:w-[280px]"
      />
      <div className="overflow-hidden rounded-[7px] border border-edge bg-panel">
        <div className={cn(layout, "border-edge py-1 text-xs text-muted")}>
          <span>{t("transfer.export.tables")}</span>
          {columns.map((column) => {
            const names = namesFor(column);
            const count = names.filter((name) => chosen[column].has(name)).length;
            return (
              <Tick
                key={column}
                label={t(column === "structure" ? "transfer.export.allStructure" : "transfer.export.allData")}
                text={t(`transfer.export.${column}`)}
                checked={count > 0 && count === names.length}
                partial={count > 0 && count < names.length}
                disabled={names.length === 0}
                onChange={(isChosen) => onChoose(column, names, isChosen)}
              />
            );
          })}
        </div>
        {shown.length === 0 && <p className="px-4 py-3 text-muted">{t("transfer.export.noMatch")}</p>}
        <div ref={setScrollElement} className="max-h-[46dvh] overflow-y-auto">
          <ul className="relative" style={{ height: rows.getTotalSize() }}>
            {rows.getVirtualItems().map(({ index, key, start }) => {
              const table = shown[index]!;
              return (
                <li
                  key={key}
                  ref={rows.measureElement}
                  data-index={index}
                  aria-setsize={shown.length}
                  aria-posinset={index + 1}
                  className={cn(layout, "absolute inset-x-0 top-0")}
                  style={{ transform: `translateY(${start}px)` }}
                >
                  <span title={table.name} className="truncate font-mono text-[13px] desktop:text-xs">
                    {table.name}
                  </span>
                  {columns.map((column) =>
                    available(column, table) ? (
                      <Tick
                        key={column}
                        label={t(column === "structure" ? "transfer.export.structureOf" : "transfer.export.dataOf", {
                          name: table.name,
                        })}
                        checked={chosen[column].has(table.name)}
                        onChange={(isChosen) => onChoose(column, [table.name], isChosen)}
                      />
                    ) : (
                      <span key={column} aria-hidden className="px-2 text-muted">
                        –
                      </span>
                    ),
                  )}
                </li>
              );
            })}
          </ul>
        </div>
      </div>
    </div>
  );
}

type TickProps = {
  label: string;
  text?: string;
  checked: boolean;
  partial?: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
};

function Tick({ label, text, checked, partial = false, disabled, onChange }: TickProps) {
  return (
    <label className="flex min-h-11 cursor-pointer items-center gap-1.5 px-2 desktop:min-h-[34px]">
      <input
        ref={(input) => {
          if (input) input.indeterminate = partial;
        }}
        type="checkbox"
        aria-label={label}
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
        className="size-5 shrink-0 accent-amber desktop:size-3.5"
      />
      {text}
    </label>
  );
}
