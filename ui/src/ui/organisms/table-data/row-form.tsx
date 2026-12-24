import { useState, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import type { Cell, CellInput, Column, System } from "@/client/api/generated/model";
import type { ApiError } from "@/client/api/request";
import {
  checkRow,
  draftOfRow,
  isSameDraft,
  originalOf,
  textOfDraft,
  type FieldDraft,
  type FieldProblem,
  type RowDraft,
} from "@/client/table-data/row-draft";
import { ChangedValue } from "@/ui/organisms/table-data/changed-value";
import { FieldEditor } from "@/ui/organisms/table-data/field-editor";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { Button } from "@/ui/primitives/button";

export type RowSubmit = { values: Record<string, CellInput>; original?: Record<string, string | null> };

type RowFormProps = {
  columns: Column[];
  system: System;
  cut?: ReadonlySet<string>;
  base?: RowDraft;
  isNew?: boolean;
  submitLabel: string;
  onSubmit: (row: RowSubmit) => Promise<unknown>;
  onReadLatest?: () => Promise<(Cell | null)[]>;
  onDirtyChange: (isDirty: boolean) => void;
  onCancel: () => void;
};

export function RowForm(props: RowFormProps) {
  const { columns, system, cut, isNew = false, submitLabel, onSubmit, onReadLatest, onDirtyChange, onCancel } = props;
  const { t } = useTranslation();
  const [base, setBase] = useState<RowDraft>(props.base ?? {});
  const [changes, setChanges] = useState<RowDraft>({});
  const [problems, setProblems] = useState<Record<string, FieldProblem>>({});
  const [conflicts, setConflicts] = useState<string[]>([]);
  const [error, setError] = useState<ApiError | null>(null);
  const [isPending, setIsPending] = useState(false);
  const mode = isNew ? "new" : props.base ? "edit" : "bulk";
  const editable = columns.filter(({ name, generated }) => !generated && !cut?.has(name));
  const cutColumns = columns.filter(({ name }) => cut?.has(name));
  const written = Object.keys(changes).filter((name) => changes[name]?.kind === "function");
  const refusedField = error && errorCodeOf(error) === "QUERY.FAILED" && written.length === 1 ? written[0] : undefined;
  const nextConflict = editable.find(({ name }) => conflicts.includes(name))?.name;
  const isBlocked = isPending || conflicts.length > 0 || (!isNew && Object.keys(changes).length === 0);

  const update = (next: RowDraft) => {
    setChanges(next);
    onDirtyChange(Object.keys(next).length > 0);
  };
  const undo = (name: string) => {
    update(without(changes, name));
    setProblems(without(problems, name));
  };
  const change = (name: string, draft: FieldDraft) => {
    const before = base[name];
    if (before && isSameDraft(before, draft)) return undo(name);
    update({ ...changes, [name]: draft });
    setProblems(without(problems, name));
  };
  const resolve = (name: string) => setConflicts(conflicts.filter((other) => other !== name));

  const rebase = async (sent: string[]) => {
    if (!onReadLatest) return;
    const latest = draftOfRow(columns, await onReadLatest());
    setConflicts(sent.filter((name) => base[name] && latest[name] && !isSameDraft(base[name], latest[name])));
    setBase(latest);
  };

  const submit = async (event: SubmitEvent) => {
    event.preventDefault();
    if (isBlocked) return;
    const checked = checkRow(editable, isNew ? { ...base, ...changes } : changes, system);
    setProblems(checked.problems);
    const firstProblem = editable.find(({ name }) => checked.problems[name]);
    if (firstProblem) {
      const field = document.getElementById(fieldId(firstProblem.name));
      return field?.querySelector<HTMLElement>("input[id], select[id], textarea[id]")?.focus();
    }

    const names = Object.keys(checked.values);
    const values = isNew
      ? Object.fromEntries(Object.entries(checked.values).filter(([, value]) => value.kind !== "default"))
      : checked.values;
    setIsPending(true);
    setError(null);
    try {
      await onSubmit({ values, original: isNew || !props.base ? undefined : originalOf(base, names) });
    } catch (failure) {
      try {
        if (errorCodeOf(failure as ApiError) !== "ROW.CHANGED") throw failure;
        await rebase(names);
      } catch (last) {
        setError(last as ApiError);
      }
    } finally {
      setIsPending(false);
    }
  };

  return (
    <form onSubmit={submit} className="flex min-h-0 flex-1 flex-col">
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto px-4 py-3">
        {editable.map((column, index) => {
          const { name } = column;
          return (
            <div key={name} id={fieldId(name)} className="flex flex-col gap-1.5">
              <FieldEditor
                column={column}
                system={system}
                mode={mode}
                draft={changes[name] ?? base[name]}
                base={base[name]}
                problem={problems[name]}
                error={error && name === refusedField && <MutationError error={error} />}
                autoFocus={index === 0}
                onChange={(draft) => change(name, draft)}
                onUndo={changes[name] && (() => undo(name))}
              />
              {conflicts.includes(name) && base[name] && (
                <ChangedValue
                  latest={textOfDraft(base[name])}
                  isNext={name === nextConflict}
                  onKeepMine={() => resolve(name)}
                  onTakeLatest={() => {
                    undo(name);
                    resolve(name);
                  }}
                />
              )}
            </div>
          );
        })}
        {cutColumns.length > 0 && (
          <p className="text-xs wrap-anywhere text-muted">
            {t("data.file.notInForm", { columns: cutColumns.map(({ name }) => name).join(", ") })}
          </p>
        )}
      </div>
      <div className="flex shrink-0 flex-col gap-2 border-t border-edge px-4 py-2.5">
        {error && !refusedField && <MutationError error={error} />}
        <div className="flex gap-2">
          <Button type="submit" variant="primary" disabled={isBlocked}>
            {submitLabel}
          </Button>
          <Button disabled={isPending} onClick={onCancel}>
            {t("data.cancel")}
          </Button>
        </div>
      </div>
    </form>
  );
}

const without = <Value,>(record: Record<string, Value>, name: string) =>
  Object.fromEntries(Object.entries(record).filter(([other]) => other !== name));

const fieldId = (name: string) => `field-${name}`;
