import { ArrowDown, ArrowUp, RefreshCw } from "lucide-react";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { FilterOp, type Column } from "@/client/api/generated/model";
import type { CheckFilter } from "@/client/hooks/use-filter-check";
import type { ColumnLayout } from "@/client/table-data/column-layout";
import { PAGE_SIZES, splitLines, takesList, type RowFilter, type TableView } from "@/client/table-data/table-view";
import { Chip } from "@/ui/molecules/chip";
import { PickList } from "@/ui/molecules/pick-list";
import { SearchSelect } from "@/ui/molecules/search-select";
import { ColumnChooser } from "@/ui/organisms/table-data/column-chooser";
import { FilterForm } from "@/ui/organisms/table-data/filter-form";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";
import { Popover } from "@/ui/primitives/popover";

type ViewBarProps = {
  columns: Column[];
  view: TableView;
  layout: ColumnLayout;
  isLoading: boolean;
  hasRegex: boolean;
  onCheckFilter: CheckFilter;
  onViewChange: (changes: Partial<TableView>) => void;
  onLayoutChange: (changes: Partial<ColumnLayout>) => void;
  onRefresh: () => void;
};

type OpenMenu = "filter" | "sort" | "columns" | number | null;

export function ViewBar(props: ViewBarProps) {
  const { columns, view, layout, isLoading, hasRegex, onCheckFilter, onViewChange, onLayoutChange, onRefresh } = props;
  const { t } = useTranslation();
  const limitId = useId();
  const [menu, setMenu] = useState<OpenMenu>(null);
  const [text, setText] = useState("");
  const { filters, sorts, limit } = view;
  const toggle = (name: OpenMenu) => (open: boolean) => setMenu(open ? name : null);
  const shownCount = columns.filter(({ name }) => !layout.hidden.includes(name)).length;

  return (
    <div className="flex shrink-0 items-center gap-2 px-4 pt-3 pb-2.5 max-tablet:overflow-x-auto max-tablet:[scrollbar-width:none] tablet:flex-wrap tablet:px-5">
      <form
        className="shrink-0"
        onSubmit={(event) => {
          event.preventDefault();
          if (!text) return;
          onViewChange({ filters: [...filters, { column: null, op: FilterOp.contains, value: text }] });
          setText("");
        }}
      >
        <Input
          type="search"
          aria-label={t("data.searchColumns")}
          placeholder={t("data.searchColumns")}
          value={text}
          onChange={(event) => setText(event.target.value)}
          className="w-[200px] desktop:h-[30px]"
        />
      </form>
      {filters.map((filter, index) => (
        <FilterChip
          key={index}
          columns={columns}
          filter={filter}
          hasRegex={hasRegex}
          onCheck={onCheckFilter}
          isOpen={menu === index}
          onOpenChange={toggle(index)}
          onChange={(next) => {
            setMenu(null);
            onViewChange({ filters: filters.toSpliced(index, 1, ...(next ? [next] : [])) });
          }}
        />
      ))}
      <Popover
        label={t("data.addFilter")}
        open={menu === "filter"}
        onOpenChange={toggle("filter")}
        trigger={<Button className="shrink-0">{t("data.addFilter")}</Button>}
      >
        <FilterForm
          columns={columns}
          hasRegex={hasRegex}
          onCheck={onCheckFilter}
          onApply={(filter) => {
            setMenu(null);
            if (filter) onViewChange({ filters: [...filters, filter] });
          }}
        />
      </Popover>
      <Divider />
      {sorts.map((sort, index) => {
        const { column, descending } = sort;
        const Arrow = descending ? ArrowDown : ArrowUp;
        return (
          <Chip
            key={column}
            label={t(descending ? "data.sortAscending" : "data.sortDescending", { name: column })}
            removeLabel={t("data.removeSort", { name: column })}
            onPress={() => onViewChange({ sorts: sorts.with(index, { column, descending: !descending }) })}
            onRemove={() => onViewChange({ sorts: sorts.toSpliced(index, 1) })}
          >
            <span className="flex items-center gap-1">
              <span className="truncate">{column}</span>
              <Arrow aria-hidden className="size-3.5 shrink-0" />
            </span>
          </Chip>
        );
      })}
      <Popover
        label={t("data.addSort")}
        open={menu === "sort"}
        onOpenChange={toggle("sort")}
        trigger={<Button className="shrink-0">{t("data.addSort")}</Button>}
      >
        <PickList
          label={t("data.findColumn")}
          noMatch={t("data.noColumn")}
          items={columns
            .filter(({ name }) => sorts.every(({ column }) => column !== name))
            .map(({ name, type }) => ({ value: name, label: name, detail: type }))}
          onPick={(column) => {
            setMenu(null);
            onViewChange({ sorts: [...sorts, { column, descending: false }] });
          }}
        />
      </Popover>
      <Divider />
      <Popover
        label={t("data.columns")}
        open={menu === "columns"}
        onOpenChange={toggle("columns")}
        trigger={
          <Button className="shrink-0">{t("data.columnCount", { shown: shownCount, count: columns.length })}</Button>
        }
      >
        <ColumnChooser columns={columns} layout={layout} onChange={onLayoutChange} />
      </Popover>
      <div className="flex shrink-0 items-center gap-2 text-xs text-muted">
        <label htmlFor={limitId}>{t("data.limit")}</label>
        <SearchSelect
          id={limitId}
          isMono
          className="desktop:h-[30px] desktop:text-xs"
          value={String(limit)}
          options={PAGE_SIZES.map((size) => ({ value: String(size), label: String(size) }))}
          onChange={(size) => onViewChange({ limit: Number(size) })}
        />
      </div>
      <Button
        className="shrink-0"
        aria-label={t("data.refresh")}
        title={t("data.refresh")}
        disabled={isLoading}
        onClick={onRefresh}
      >
        <RefreshCw aria-hidden className="size-3.5" />
      </Button>
    </div>
  );
}

type FilterChipProps = {
  columns: Column[];
  filter: RowFilter;
  hasRegex: boolean;
  onCheck: CheckFilter;
  isOpen: boolean;
  onOpenChange: (open: boolean) => void;
  onChange: (filter: RowFilter | undefined) => void;
};

function FilterChip({ filter, isOpen, onOpenChange, onChange, ...form }: FilterChipProps) {
  const { t } = useTranslation();
  const [chip, setChip] = useState<HTMLSpanElement | null>(null);
  const { column, op, value } = filter;
  const name = column ?? t("data.anyColumn");
  const lines = takesList(op) ? splitLines(value ?? "") : [];

  return (
    <span ref={setChip} className="shrink-0">
      <Chip
        label={t("data.editFilter", { name })}
        removeLabel={t("data.removeFilter", { name })}
        onPress={() => onOpenChange(true)}
        onRemove={() => onChange(undefined)}
      >
        {name} <span className="text-muted">{t(`data.op.${op}`)}</span>{" "}
        <span className="text-str">
          {lines.length > 3 ? t("data.valueCount", { count: lines.length }) : lines.join(", ") || value}
        </span>
      </Chip>
      {chip && (
        <Popover
          label={t("data.editFilter", { name })}
          anchor={chip}
          open={isOpen}
          onOpenChange={onOpenChange}
          onCloseAutoFocus={() => chip.querySelector("button")?.focus()}
        >
          <FilterForm {...form} filter={filter} onApply={onChange} />
        </Popover>
      )}
    </span>
  );
}

function Divider() {
  return <span aria-hidden className="h-5 w-px shrink-0 bg-edge" />;
}
