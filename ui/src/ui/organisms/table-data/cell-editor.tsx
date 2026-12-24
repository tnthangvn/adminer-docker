import { useState, type KeyboardEvent, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import { useGetRow } from "@/client/api/generated/browse/browse";
import type { Cell, CellInput, Column, RowKey, System } from "@/client/api/generated/model";
import type { ApiError } from "@/client/api/request";
import { shownRow } from "@/client/hooks/use-row-changes";
import type { TableAddress } from "@/client/paths";
import { formatJson } from "@/client/table-data/format-json";
import {
  checkField,
  draftOfCell,
  isSameDraft,
  textOfDraft,
  type FieldDraft,
  type FieldProblem,
} from "@/client/table-data/row-draft";
import { BinaryFile } from "@/ui/organisms/table-data/binary-file";
import { ChangedValue } from "@/ui/organisms/table-data/changed-value";
import { FieldEditor } from "@/ui/organisms/table-data/field-editor";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { Button } from "@/ui/primitives/button";
import { Popover } from "@/ui/primitives/popover";
import { Skeleton } from "@/ui/primitives/skeleton";

type SaveCell = (value: CellInput, original: string | null) => Promise<unknown>;

type CellEditorProps = {
  address: TableAddress;
  system: System;
  column: Column;
  columnIndex: number;
  cell: Cell | null;
  rowKey?: RowKey;
  canEdit: boolean;
  startsInView: boolean;
  anchor: DOMRect;
  onSave: SaveCell;
  onFileSaved: () => void;
  onReadLatest: () => Promise<Cell | null>;
  onDirtyChange: (isDirty: boolean) => void;
  onCopy: (text: string) => void;
  onClose: () => void;
};

export function CellEditor(props: CellEditorProps) {
  const { address, column, columnIndex, cell, rowKey, canEdit, startsInView, anchor } = props;
  const { onFileSaved, onDirtyChange, onCopy, onClose } = props;
  const { connectionId, database, schema, table } = address;
  const { t } = useTranslation();
  const [isViewing, setIsViewing] = useState(startsInView);
  const [isDirty, setIsDirty] = useState(false);
  const [fileIsDirty, setFileIsDirty] = useState(false);
  const isCut = cell?.truncated === true && rowKey !== undefined;
  const { data, error } = useGetRow(connectionId, database, schema, table, shownRow(rowKey ?? {}), {
    query: { enabled: isCut },
  });
  const changeDirty = (next: boolean) => {
    setIsDirty(next);
    onDirtyChange(next);
  };
  const whole = isCut ? data?.cells[columnIndex] : cell;

  return (
    <Popover
      label={column.name}
      anchor={{ getBoundingClientRect: () => anchor }}
      open
      sideOffset={-anchor.height}
      onOpenChange={onClose}
      onInteractOutside={(event) => isDirty && event.preventDefault()}
      className={isViewing ? "w-[520px]" : "w-[340px]"}
    >
      {error ? (
        <div className="p-3">
          <MutationError error={error} />
        </div>
      ) : whole === undefined ? (
        <div role="status" aria-label={t("app.loading")} className="p-3">
          <Skeleton className="w-40" />
        </div>
      ) : isViewing ? (
        <div className="flex min-h-0 flex-col">
          <pre
            tabIndex={0}
            className="max-h-[50vh] min-h-0 overflow-auto p-3 font-mono text-xs wrap-anywhere whitespace-pre-wrap -outline-offset-2!"
          >
            {formatJson(whole?.text ?? "")}
          </pre>
          <div className="flex shrink-0 flex-wrap items-center gap-2 border-t border-edge p-2.5">
            {canEdit && <Button onClick={() => setIsViewing(false)}>{t("data.edit")}</Button>}
            {whole?.truncated ? (
              <p className="text-xs text-muted">{t("data.cutText")}</p>
            ) : (
              <Button onClick={() => onCopy(whole?.text ?? "")}>{t("data.copy")}</Button>
            )}
          </div>
        </div>
      ) : (
        <>
          {!whole?.truncated && !fileIsDirty && <CellForm {...props} cell={whole} onDirtyChange={changeDirty} />}
          {column.kind === "binary" && rowKey && (
            <div className="border-t border-edge p-2.5 first:border-t-0">
              <BinaryFile
                address={address}
                system={props.system}
                columnName={column.name}
                rowKey={rowKey}
                isNull={whole === null}
                canReplace={canEdit && (!isDirty || fileIsDirty)}
                startsOpen={whole === null || whole.truncated}
                onSaved={onFileSaved}
                onDirtyChange={(next) => {
                  setFileIsDirty(next);
                  changeDirty(next);
                }}
              />
            </div>
          )}
        </>
      )}
    </Popover>
  );
}

type CellFormProps = Pick<
  CellEditorProps,
  "system" | "column" | "cell" | "onSave" | "onReadLatest" | "onDirtyChange" | "onClose"
>;

function CellForm({ system, column, cell, onSave, onReadLatest, onDirtyChange, onClose }: CellFormProps) {
  const { t } = useTranslation();
  const [base, setBase] = useState(() => draftOfCell(cell));
  const [draft, setDraft] = useState(base);
  const [problem, setProblem] = useState<FieldProblem>();
  const [hasChanged, setHasChanged] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);
  const [isPending, setIsPending] = useState(false);

  const change = (next: FieldDraft) => {
    setDraft(next);
    setProblem(undefined);
    onDirtyChange(!isSameDraft(next, base));
  };
  const save = async () => {
    if (isPending) return;
    if (isSameDraft(draft, base)) return onClose();
    const checked = checkField(column, draft, system);
    if (typeof checked === "string") return setProblem(checked);
    setIsPending(true);
    setError(null);
    try {
      await onSave(checked, textOfDraft(base));
      onClose();
    } catch (failure) {
      try {
        if (errorCodeOf(failure as ApiError) !== "ROW.CHANGED") throw failure;
        setBase(draftOfCell(await onReadLatest()));
        setHasChanged(true);
      } catch (last) {
        setError(last as ApiError);
      }
    } finally {
      setIsPending(false);
    }
  };
  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    if (!hasChanged) void save();
  };
  const saveOnEnter = (event: KeyboardEvent) => {
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
    if (!(event.target instanceof HTMLTextAreaElement)) return;
    event.preventDefault();
    if (!hasChanged) void save();
  };

  return (
    <form onSubmit={submit} onKeyDown={saveOnEnter} className="flex flex-col gap-2 p-2.5">
      <FieldEditor
        column={column}
        system={system}
        mode="edit"
        draft={draft}
        base={base}
        problem={problem}
        autoFocus
        onChange={change}
      />
      {hasChanged && (
        <ChangedValue latest={textOfDraft(base)} isPending={isPending} onKeepMine={save} onTakeLatest={onClose} />
      )}
      {error && <MutationError error={error} />}
      {!hasChanged && (
        <div className="flex gap-2">
          <Button type="submit" variant="primary" disabled={isPending}>
            {t("data.save")}
          </Button>
          <Button disabled={isPending} onClick={onClose}>
            {t("data.cancel")}
          </Button>
        </div>
      )}
    </form>
  );
}
