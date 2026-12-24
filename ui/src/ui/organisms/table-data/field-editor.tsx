import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { Column, System } from "@/client/api/generated/model";
import {
  functionsFor,
  functionSql,
  isMadeHere,
  newUuid,
  type CellFunction,
  type EditMode,
} from "@/client/table-data/cell-functions";
import { hasMixedLineBreaks, keepLineBreaks } from "@/client/line-breaks";
import { formatJson, isJson } from "@/client/table-data/format-json";
import { textOfDraft, type FieldDraft, type FieldProblem } from "@/client/table-data/row-draft";
import { ValueInput } from "@/ui/molecules/value-input";
import { DecimalInput } from "@/ui/primitives/decimal-input";
import { Input } from "@/ui/primitives/input";
import { Select } from "@/ui/primitives/select";
import { Textarea } from "@/ui/primitives/textarea";
import { ToggleText } from "@/ui/primitives/toggle-text";

type FieldEditorProps = {
  column: Column;
  system: System;
  mode: EditMode;
  draft: FieldDraft | undefined;
  base?: FieldDraft;
  problem?: FieldProblem;
  error?: ReactNode;
  autoFocus?: boolean;
  onChange: (draft: FieldDraft) => void;
  onUndo?: () => void;
};

export function FieldEditor(props: FieldEditorProps) {
  const { column, system, mode, draft, base, problem, error, autoFocus, onChange, onUndo } = props;
  const functions = functionsFor(column, system, mode);
  const { t } = useTranslation();
  const id = useId();
  const { name, type, kind, nullable, hasDefault, enumValues, comment } = column;
  const text = textOfDraft(draft);
  const original = textOfDraft(base);
  const losesLineBreaks = text !== null && text !== original && hasMixedLineBreaks(original ?? "");
  const note = draft?.kind === "function" ? noteOf(draft.name, system) : undefined;
  const control = {
    id,
    autoFocus,
    "aria-invalid": problem || error ? (true as const) : undefined,
    "aria-describedby": problem || error || note || comment ? `${id}-note` : undefined,
  };

  const choose = (choice: string) => {
    const chosen = functions.find((option) => option === choice);
    if (choice === "null" || choice === "default") onChange({ kind: choice });
    else if (!chosen) onChange({ kind: "value", text: "" });
    else if (isMadeHere(chosen, system)) onChange({ kind: "value", text: newUuid() });
    else onChange({ kind: "function", name: chosen, text: "" });
  };

  const renderInput = () => {
    if (draft?.kind !== "function") {
      return (
        <ValueInput
          {...control}
          kind={kind}
          enumValues={enumValues}
          value={text}
          emptyLabel={draft ? { value: "", null: "NULL", default: "DEFAULT" }[draft.kind] : t("data.unchanged")}
          onValueChange={(next) =>
            onChange({ kind: "value", text: kind === "enum" ? next : keepLineBreaks(original, next) })
          }
          onNull={nullable ? () => onChange({ kind: "null" }) : undefined}
        />
      );
    }
    if (draft.name === "sql") {
      return <Textarea {...control} value={draft.text} onChange={({ target }) => write(target.value)} />;
    }
    if (draft.name === "increase" || draft.name === "decrease") {
      return <DecimalInput {...control} value={draft.text} onValueChange={write} />;
    }
    return <Input {...control} readOnly value={functionSql(column, system, draft.name, "")} />;
  };
  const write = (next: string) => {
    if (draft?.kind === "function") onChange({ ...draft, text: next });
  };

  return (
    <div className="flex flex-col gap-1">
      <div className="flex min-h-6 items-center gap-2 text-[11px]">
        <label htmlFor={id} title={`${name} ${type}`} className="min-w-0 truncate font-mono">
          {name} <span className="text-muted">{type}</span>
        </label>
        <span className="ml-auto flex shrink-0 gap-1">
          {onUndo && <ToggleText onPress={onUndo}>{t("data.undo")}</ToggleText>}
          {kind === "json" && text !== null && isJson(text) && (
            <ToggleText onPress={() => onChange({ kind: "value", text: keepLineBreaks(original, formatJson(text)) })}>
              {t("data.format")}
            </ToggleText>
          )}
          <Select
            aria-label={t("data.fillWith", { name })}
            value={draft?.kind === "function" ? draft.name : (draft?.kind ?? "")}
            onChange={({ target }) => choose(target.value)}
            className="h-9 w-auto max-w-[170px] border-transparent bg-transparent pr-7 text-xs text-muted hover:text-fg tablet:h-9 tablet:text-xs desktop:h-6 desktop:text-[11px]"
          >
            {!draft && (
              <option value="" disabled>
                {t("data.unchanged")}
              </option>
            )}
            <option value="value">{t("data.function.value")}</option>
            {nullable && <option value="null">NULL</option>}
            {hasDefault && <option value="default">{t("data.function.default")}</option>}
            {functions.map((option) => (
              <option key={option} value={option}>
                {t(`data.function.${option}`)}
              </option>
            ))}
          </Select>
        </span>
      </div>
      {renderInput()}
      {losesLineBreaks && (
        <p role="status" className="text-xs text-amber">
          {t("app.mixedLineBreaks")}
        </p>
      )}
      {(problem || error || note || comment) && (
        <div
          id={`${id}-note`}
          role={problem && "alert"}
          className={problem ? "text-xs text-bin" : "text-xs text-muted"}
        >
          {problem ? t(`data.problem.${problem}`) : (error ?? (note ? t(`data.functionNote.${note}`) : comment))}
        </div>
      )}
    </div>
  );
}

function noteOf(name: CellFunction, system: System) {
  if (name === "sql") return "sql";
  if (name === "increase" || name === "decrease") return "amount";
  return system === "sqlite" ? "utc" : undefined;
}
