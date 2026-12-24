import { useState, type ClipboardEvent, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { FilterOp, type Column } from "@/client/api/generated/model";
import { FILTER_OPS, splitLines, takesValue, type RowFilter } from "@/client/table-data/table-view";
import { PickButton, PickList } from "@/ui/molecules/pick-list";
import { ValueInput } from "@/ui/molecules/value-input";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";
import { Select } from "@/ui/primitives/select";
import { Textarea } from "@/ui/primitives/textarea";

const ANY_COLUMN_OPS: FilterOp[] = [FilterOp.contains, FilterOp.startsWith, FilterOp.eq];
const EXACT_OPS: FilterOp[] = [FilterOp.eq, FilterOp.ne, FilterOp.lt, FilterOp.le, FilterOp.gt, FilterOp.ge];
const EXACT_KINDS = ["boolean", "enum", "date", "time", "timestamp"];

type FilterFormProps = { columns: Column[]; filter?: RowFilter; onApply: (filter: RowFilter | undefined) => void };

export function FilterForm({ columns, filter, onApply }: FilterFormProps) {
  const { t } = useTranslation();
  const [name, setName] = useState(filter?.column);
  const [op, setOp] = useState<FilterOp>(filter?.op ?? FilterOp.contains);
  const [value, setValue] = useState(filter?.value ?? "");
  const column = columns.find((candidate) => candidate.name === name);

  if (name === undefined) {
    const pick = (next: string | null) => {
      const kind = columns.find((candidate) => candidate.name === next)?.kind;
      setOp(next === null || kind === "text" ? FilterOp.contains : FilterOp.eq);
      setName(next);
    };
    return (
      <PickList
        label={t("data.findColumn")}
        noMatch={t("data.noColumn")}
        items={columns.map(({ name: value, type }) => ({ value, label: value, detail: type }))}
        first={
          <PickButton onClick={() => pick(null)}>
            <span className="font-sans">{t("data.anyColumn")}</span>
          </PickButton>
        }
        onPick={pick}
      />
    );
  }

  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    const isBlank = op === FilterOp.in ? splitLines(value).length === 0 : value === "";
    if (!takesValue(op)) onApply({ column: name, op, value: null });
    else onApply(isBlank ? undefined : { column: name, op, value });
  };
  const paste = (event: ClipboardEvent) => {
    if (name === null || op === FilterOp.in) return;
    const lines = splitLines(event.clipboardData.getData("text"));
    if (lines.length < 2) return;
    event.preventDefault();
    setOp(FilterOp.in);
    setValue(lines.join("\n"));
  };
  const changeOp = (next: FilterOp) => {
    if (op === FilterOp.in) setValue(splitLines(value)[0] ?? "");
    setOp(next);
  };
  const input = { "aria-label": t("data.filterValue"), autoFocus: true };

  return (
    <form onSubmit={submit} onPaste={paste} className="flex flex-col gap-2 p-3">
      <Button className="justify-start font-mono" onClick={() => setName(undefined)}>
        <span className="truncate">{name ?? t("data.anyColumn")}</span>
      </Button>
      <Select
        aria-label={t("data.filterOp")}
        value={op}
        onChange={({ target }) => changeOp(FILTER_OPS.find((option) => option === target.value) ?? op)}
      >
        {(name === null ? ANY_COLUMN_OPS : FILTER_OPS).map((option) => (
          <option key={option} value={option}>
            {t(`data.op.${option}`)}
          </option>
        ))}
      </Select>
      {op === FilterOp.in ? (
        <>
          <Textarea {...input} key="list" rows={4} value={value} onChange={(event) => setValue(event.target.value)} />
          <p className="text-xs text-muted">{t("data.onePerLine")}</p>
        </>
      ) : !takesValue(op) ? null : column && EXACT_KINDS.includes(column.kind) && EXACT_OPS.includes(op) ? (
        <ValueInput
          {...input}
          kind={column.kind}
          enumValues={column.enumValues}
          value={value || null}
          onValueChange={setValue}
        />
      ) : (
        <Input {...input} key="one" value={value} onChange={(event) => setValue(event.target.value)} />
      )}
      <Button type="submit" variant="primary">
        {t("data.apply")}
      </Button>
    </form>
  );
}
