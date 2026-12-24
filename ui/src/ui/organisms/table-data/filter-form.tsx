import { useId, useState, type ClipboardEvent, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { FilterOp, type Column } from "@/client/api/generated/model";
import { useErrorText } from "@/client/hooks/use-error-text";
import type { CheckFilter } from "@/client/hooks/use-filter-check";
import {
  FILTER_OPS,
  isNegative,
  MAX_REGEX_LENGTH,
  splitLines,
  takesList,
  takesRegex,
  takesValue,
  type RowFilter,
} from "@/client/table-data/table-view";
import { PickButton, PickList } from "@/ui/molecules/pick-list";
import { ValueInput } from "@/ui/molecules/value-input";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";
import { Select } from "@/ui/primitives/select";
import { Textarea } from "@/ui/primitives/textarea";

const ANY_COLUMN_OPS: FilterOp[] = [FilterOp.contains, FilterOp.startsWith, FilterOp.eq];
const EXACT_OPS: FilterOp[] = [FilterOp.eq, FilterOp.ne, FilterOp.lt, FilterOp.le, FilterOp.gt, FilterOp.ge];
const EXACT_KINDS = ["boolean", "enum", "date", "time", "timestamp"];

type FilterFormProps = {
  columns: Column[];
  filter?: RowFilter;
  hasRegex: boolean;
  onCheck: CheckFilter;
  onApply: (filter: RowFilter | undefined) => void;
};

export function FilterForm({ columns, filter, hasRegex, onCheck, onApply }: FilterFormProps) {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const problemId = useId();
  const [name, setName] = useState(filter?.column);
  const [op, setOp] = useState<FilterOp>(filter?.op ?? FilterOp.contains);
  const [value, setValue] = useState(filter?.value ?? "");
  const [problem, setProblem] = useState<string>();
  const [isChecking, setIsChecking] = useState(false);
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

  const isList = takesList(op);
  const isRegex = takesRegex(op);
  const isBlank = isList ? splitLines(value).length === 0 : value === "";
  const ops = name === null ? ANY_COLUMN_OPS : FILTER_OPS;
  const shownOps = ops.filter((option) => hasRegex || option === op || !takesRegex(option));

  const change = (next: string) => {
    setValue(next);
    setProblem(undefined);
  };
  const submit = async (event: SubmitEvent) => {
    event.preventDefault();
    if (isChecking) return;
    if (!takesValue(op)) return onApply({ column: name, op, value: null });
    const next = { column: name, op, value };
    if (isRegex) {
      if ([...value].length > MAX_REGEX_LENGTH) return setProblem(t("data.regexLength"));
      setIsChecking(true);
      const error = await onCheck(next);
      setIsChecking(false);
      if (error) return setProblem(error.info?.error?.message ?? errorText(error));
    }
    onApply(isBlank ? undefined : next);
  };
  const paste = (event: ClipboardEvent) => {
    if (name === null || isList || isRegex) return;
    const lines = splitLines(event.clipboardData.getData("text"));
    if (lines.length < 2) return;
    event.preventDefault();
    setOp(isNegative(op) ? FilterOp.notIn : FilterOp.in);
    setValue(lines.join("\n"));
  };
  const changeOp = (next: FilterOp) => {
    if (isList && !takesList(next)) setValue(splitLines(value)[0] ?? "");
    setProblem(undefined);
    setOp(next);
  };
  const input = {
    "aria-label": t("data.filterValue"),
    "aria-invalid": problem ? (true as const) : undefined,
    "aria-describedby": problem ? problemId : undefined,
    autoFocus: true,
  };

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
        {shownOps.map((option) => (
          <option key={option} value={option}>
            {t(`data.op.${option}`)}
          </option>
        ))}
      </Select>
      {isList ? (
        <>
          <Textarea {...input} key="list" rows={4} value={value} onChange={(event) => change(event.target.value)} />
          <p className="text-xs text-muted">{t("data.onePerLine")}</p>
        </>
      ) : !takesValue(op) ? null : column && EXACT_KINDS.includes(column.kind) && EXACT_OPS.includes(op) ? (
        <ValueInput
          {...input}
          kind={column.kind}
          enumValues={column.enumValues}
          value={value || null}
          onValueChange={change}
        />
      ) : (
        <Input {...input} key="one" value={value} onChange={(event) => change(event.target.value)} />
      )}
      {problem && (
        <p id={problemId} role="alert" className="text-xs wrap-anywhere text-bin">
          {problem}
        </p>
      )}
      {isNegative(op) && <p className="text-xs text-muted">{t("data.nullLeftOut")}</p>}
      <Button type="submit" variant="primary" disabled={isChecking || (isBlank && (isList || isRegex))}>
        {t("data.apply")}
      </Button>
    </form>
  );
}
