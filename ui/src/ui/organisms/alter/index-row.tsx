import { useState, type Dispatch } from "react";
import { useTranslation } from "react-i18next";
import type { FormProblem } from "@/client/alter/form-problems";
import type { ColumnForm, FormAction, IndexForm, IndexKind } from "@/client/alter/table-form";
import { Chip } from "@/ui/molecules/chip";
import { Field } from "@/ui/molecules/field";
import { PickList } from "@/ui/molecules/pick-list";
import { SearchSelect } from "@/ui/molecules/search-select";
import { PartRow } from "@/ui/organisms/alter/part-row";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";
import { Popover } from "@/ui/primitives/popover";

const KINDS: IndexKind[] = ["primary", "unique", "plain"];

type IndexRowProps = {
  index: IndexForm;
  columns: ColumnForm[];
  canBePrimary: boolean;
  nameProblem?: FormProblem;
  columnsProblem?: FormProblem;
  dispatch: Dispatch<FormAction>;
};

export function IndexRow({ index, columns, canBePrimary, nameProblem, columnsProblem, dispatch }: IndexRowProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState<number | null>(null);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const { id, originalName, name, kind, definition } = index;
  const shownName = originalName ?? name;
  const change = (values: Partial<IndexForm>) => dispatch({ type: "change", list: "indexes", id, values });
  const nameOf = (column: string) => columns.find((other) => other.id === column)?.name ?? column;
  const free = columns.filter((column) => !column.isRemoved && column.name && !index.columns.includes(column.id));

  return (
    <PartRow
      label={t("alter.index", { name: shownName || t("alter.unnamed") })}
      name={shownName}
      isRemoved={index.isRemoved}
      className="tablet:grid-cols-2 desktop:grid-cols-[150px_minmax(0,1fr)_minmax(0,2fr)]"
      onRemove={() => dispatch({ type: "remove", list: "indexes", id })}
      onRestore={() => dispatch({ type: "restore", list: "indexes", id })}
    >
      <Field label={t("alter.kind")}>
        {(control) => (
          <SearchSelect
            {...control}
            value={kind}
            options={KINDS.map((known) => ({
              value: known,
              label: t(`alter.indexKind.${known}`),
              isDisabled: known === "primary" && !canBePrimary && kind !== "primary",
            }))}
            onChange={(next) => change({ kind: next })}
          />
        )}
      </Field>
      <Field label={t("alter.optionalName")} error={nameProblem && t(`alter.problem.${nameProblem}`)}>
        {(control) => <Input {...control} value={name} onChange={(event) => change({ name: event.target.value })} />}
      </Field>
      <div className="min-w-0 tablet:max-desktop:col-span-2">
        <Field label={t("alter.indexColumns")} error={columnsProblem && t(`alter.problem.${columnsProblem}`)}>
          {(control) => (
            <div className="flex flex-wrap gap-2">
              {index.columns.map((column, position) => (
                <Chip
                  key={column}
                  label={t("alter.changeColumn", { name: nameOf(column) })}
                  removeLabel={t("alter.removeColumn", { name: nameOf(column) })}
                  onPress={() => setOpen(position)}
                  onRemove={() => change({ columns: index.columns.toSpliced(position, 1) })}
                >
                  {nameOf(column)}
                </Chip>
              ))}
              <Button
                {...control}
                ref={setAnchor}
                aria-label={t("alter.addIndexColumn")}
                onClick={() => setOpen(index.columns.length)}
              >
                {t("alter.addIndexColumn")}
              </Button>
              {anchor && (
                <Popover
                  label={t("alter.chooseColumn")}
                  anchor={anchor}
                  open={open !== null}
                  onOpenChange={(isOpen) => !isOpen && setOpen(null)}
                  onCloseAutoFocus={() => anchor.focus()}
                >
                  <PickList
                    label={t("alter.findColumn")}
                    noMatch={t("alter.noColumn")}
                    items={free.map((column) => ({ value: column.name, label: column.name, detail: column.type }))}
                    onPick={(picked) => {
                      const column = free.find((other) => other.name === picked);
                      if (column && open !== null) change({ columns: index.columns.toSpliced(open, 1, column.id) });
                      setOpen(null);
                    }}
                  />
                </Popover>
              )}
            </div>
          )}
        </Field>
        {definition && !/ USING btree \([^()]*\)$/.test(definition) && kind === "plain" && (
          <p className="mt-1.5 font-mono text-[11px] text-muted wrap-anywhere">{definition}</p>
        )}
      </div>
    </PartRow>
  );
}
