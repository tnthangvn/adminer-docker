import { useId } from "react";
import { useTranslation } from "react-i18next";
import type { Column } from "@/client/api/generated/model";
import { formatJson, isJson } from "@/client/table-data/format-json";
import type { FieldDraft, FieldProblem } from "@/client/table-data/row-draft";
import { ValueInput } from "@/ui/molecules/value-input";
import { ToggleText } from "@/ui/primitives/toggle-text";

type FieldEditorProps = {
  column: Column;
  draft: FieldDraft | undefined;
  problem?: FieldProblem;
  autoFocus?: boolean;
  onChange: (draft: FieldDraft) => void;
  onUndo?: () => void;
};

export function FieldEditor({ column, draft, problem, autoFocus, onChange, onUndo }: FieldEditorProps) {
  const { t } = useTranslation();
  const id = useId();
  const { name, type, kind, nullable, hasDefault, enumValues, comment } = column;
  const emptyLabels = { value: "", null: "NULL", default: "DEFAULT" };
  const text = draft?.kind === "value" ? draft.text : null;
  const toggle = (next: "null" | "default") =>
    onChange(draft?.kind === next ? { kind: "value", text: "" } : { kind: next });

  return (
    <div className="flex flex-col gap-1">
      <div className="flex min-h-6 items-center gap-2 text-[11px]">
        <label htmlFor={id} title={`${name} ${type}`} className="min-w-0 truncate font-mono">
          {name} <span className="text-muted">{type}</span>
        </label>
        <span className="ml-auto flex shrink-0 gap-1">
          {onUndo && <ToggleText onPress={onUndo}>{t("data.undo")}</ToggleText>}
          {kind === "json" && text !== null && isJson(text) && (
            <ToggleText onPress={() => onChange({ kind: "value", text: formatJson(text) })}>
              {t("data.format")}
            </ToggleText>
          )}
          {hasDefault && (
            <ToggleText isPressed={draft?.kind === "default"} onPress={() => toggle("default")}>
              Default
            </ToggleText>
          )}
          {nullable && (
            <ToggleText isPressed={draft?.kind === "null"} onPress={() => toggle("null")}>
              NULL
            </ToggleText>
          )}
        </span>
      </div>
      <ValueInput
        id={id}
        kind={kind}
        enumValues={enumValues}
        value={text}
        emptyLabel={draft ? emptyLabels[draft.kind] : t("data.unchanged")}
        autoFocus={autoFocus}
        aria-invalid={problem && true}
        aria-describedby={problem || comment ? `${id}-note` : undefined}
        onValueChange={(next) => onChange({ kind: "value", text: next })}
        onNull={nullable ? () => onChange({ kind: "null" }) : undefined}
      />
      {(problem || comment) && (
        <p id={`${id}-note`} role={problem && "alert"} className={problem ? "text-xs text-bin" : "text-xs text-muted"}>
          {problem ? t(`data.problem.${problem}`) : comment}
        </p>
      )}
    </div>
  );
}
