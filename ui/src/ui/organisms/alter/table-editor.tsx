import { useEffect, useMemo, useReducer, useRef, useState, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import { problemsOf } from "@/client/alter/form-problems";
import { lossesOf } from "@/client/alter/losses";
import { changeForm, draftOf, formOf, newForm } from "@/client/alter/table-form";
import { useListColumnTypes } from "@/client/api/generated/alter/alter";
import { System, type Connection, type Structure } from "@/client/api/generated/model";
import { errorCodeOf } from "@/client/api/error-code";
import { useErrorText } from "@/client/hooks/use-error-text";
import { useTableChange, type Conflict, type OpenedTable, type Review } from "@/client/hooks/use-table-change";
import { useUnsavedChanges } from "@/client/hooks/use-unsaved-changes";
import { structurePath, tablesPath, type SchemaAddress } from "@/client/paths";
import { Field } from "@/ui/molecules/field";
import { ChangeConflict } from "@/ui/organisms/alter/change-conflict";
import { ChangeReview } from "@/ui/organisms/alter/change-review";
import { ColumnHeader, ColumnRow } from "@/ui/organisms/alter/column-row";
import { ForeignKeyRow } from "@/ui/organisms/alter/foreign-key-row";
import { IndexRow } from "@/ui/organisms/alter/index-row";
import { PartList } from "@/ui/organisms/alter/part-row";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";

const NO_LOSSES = { columns: [], types: [], indexes: [], foreignKeys: [], checks: [] };

type TableEditorProps = {
  address: SchemaAddress;
  connection: Connection;
  opened?: OpenedTable;
  onReload?: (latest: Structure) => void;
};

export function TableEditor({ address, connection, opened, onReload }: TableEditorProps) {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const navigate = useNavigate();
  const formElement = useRef<HTMLFormElement>(null);
  const { connectionId, database, schema } = address;
  const { system, capabilities } = connection;
  const hasComments = system !== System.sqlite;

  const [initial] = useState(() => (opened ? formOf(opened.name, schema, opened.structure) : newForm(schema)));
  const [form, dispatch] = useReducer(changeForm, initial);
  const [checks, setChecks] = useState(0);
  const [review, setReview] = useState<Review>();
  const [conflict, setConflict] = useState<Conflict>();
  const { setDirty } = useUnsavedChanges();
  const { preview, apply } = useTableChange(address, opened);
  const { data: columnTypes } = useListColumnTypes(connectionId, database);

  const types = useMemo(
    () =>
      (columnTypes?.groups ?? []).flatMap(({ name, types: names }) =>
        names.map((value) => ({ value, label: value, detail: t(`alter.typeGroup.${name}` as "alter.typeGroup.text") })),
      ),
    [columnTypes, t],
  );
  const functions = useMemo(
    () => (columnTypes?.defaultFunctions ?? []).map((value) => ({ value, label: value })),
    [columnTypes],
  );

  const problems = checks > 0 ? problemsOf(form, system) : {};
  const isNameTaken = preview.error !== null && errorCodeOf(preview.error) === "TABLE.EXISTS";
  const primary = form.indexes.find(({ kind, isRemoved }) => kind === "primary" && !isRemoved);
  const isDirty = JSON.stringify(draftOf(form, schema)) !== JSON.stringify(draftOf(initial, schema));

  useEffect(() => setDirty(isDirty), [setDirty, isDirty]);

  useEffect(() => {
    if (checks > 0 || isNameTaken) {
      formElement.current?.querySelector<HTMLElement>("input[aria-invalid], button[aria-invalid]")?.focus();
    }
  }, [checks, isNameTaken]);

  const settle = (result: Review | Conflict) => {
    if (result.kind === "review") return setReview(result);
    setReview(undefined);
    setConflict(result);
  };

  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    if (preview.isPending || conflict) return;
    const isValid = Object.keys(problemsOf(form, system)).length === 0;
    setChecks(isValid ? 0 : checks + 1);
    if (!isValid) return preview.reset();
    apply.reset();
    preview.mutate(draftOf(form, schema), { onSuccess: settle });
  };

  const applyReview = () => {
    if (!review) return;
    apply.mutate(review, {
      onSuccess: (found) => {
        if (found) return settle(found);
        setDirty(false);
        void navigate(structurePath({ ...address, table: review.draft.name }));
      },
    });
  };

  const leave = () =>
    navigate(opened ? structurePath({ ...address, table: opened.name }) : tablesPath(connectionId, database, schema));

  if (review) {
    return (
      <ChangeReview
        review={review}
        table={opened?.name ?? review.draft.name}
        losses={opened ? lossesOf(opened.structure, form, system) : NO_LOSSES}
        canUndo={system !== System.mysql}
        error={apply.error}
        isPending={apply.isPending}
        onApply={applyReview}
        onBack={() => setReview(undefined)}
      />
    );
  }

  const problemText = problems["table.name"] && t(`alter.problem.${problems["table.name"]}`);

  return (
    <form ref={formElement} noValidate onSubmit={submit} className="flex min-h-0 flex-1 flex-col">
      <div className="min-h-0 flex-1 overflow-auto">
        <div className="grid gap-3 px-4 py-4 tablet:grid-cols-2 tablet:px-5">
          <Field
            label={t("alter.tableName")}
            error={problemText ?? (isNameTaken && preview.error ? errorText(preview.error) : undefined)}
          >
            {(control) => (
              <Input
                {...control}
                autoFocus={!opened}
                value={form.name}
                onChange={(event) => {
                  dispatch({ type: "table", values: { name: event.target.value } });
                  if (isNameTaken) preview.reset();
                }}
              />
            )}
          </Field>
          {hasComments && (
            <Field label={t("alter.tableComment")}>
              {(control) => (
                <Input
                  {...control}
                  className="font-sans"
                  value={form.comment}
                  onChange={(event) => dispatch({ type: "table", values: { comment: event.target.value } })}
                />
              )}
            </Field>
          )}
        </div>
        <PartList
          title={t("alter.columns")}
          hint={opened && system === System.postgresql ? t("alter.orderHint") : undefined}
          addLabel={t("alter.addColumn")}
          header={<ColumnHeader hasComments={hasComments} />}
          onAdd={() => dispatch({ type: "add", list: "columns", schema })}
        >
          {form.columns.map((column) => (
            <ColumnRow
              key={column.id}
              column={column}
              types={types}
              functions={functions}
              isInPrimaryKey={primary?.columns.includes(column.id) ?? false}
              hasComments={hasComments}
              nameProblem={problems[`${column.id}.name`]}
              typeProblem={problems[`${column.id}.type`]}
              defaultProblem={problems[`${column.id}.default`]}
              identityProblem={problems[`${column.id}.identity`]}
              dispatch={dispatch}
            />
          ))}
        </PartList>
        <PartList
          title={t("alter.indexes")}
          addLabel={t("alter.addIndex")}
          onAdd={() => dispatch({ type: "add", list: "indexes", schema })}
        >
          {form.indexes.map((index) => (
            <IndexRow
              key={index.id}
              index={index}
              columns={form.columns}
              canBePrimary={!primary}
              nameProblem={problems[`${index.id}.name`]}
              columnsProblem={problems[`${index.id}.columns`]}
              dispatch={dispatch}
            />
          ))}
        </PartList>
        <PartList
          title={t("alter.foreignKeys")}
          addLabel={t("alter.addForeignKey")}
          onAdd={() => dispatch({ type: "add", list: "foreignKeys", schema })}
        >
          {form.foreignKeys.map((foreignKey) => (
            <ForeignKeyRow
              key={foreignKey.id}
              foreignKey={foreignKey}
              address={address}
              tableName={opened?.name ?? null}
              columns={form.columns}
              hasSchemas={capabilities.schemas}
              nameProblem={problems[`${foreignKey.id}.name`]}
              tableProblem={problems[`${foreignKey.id}.table`]}
              columnsProblem={problems[`${foreignKey.id}.columns`]}
              dispatch={dispatch}
            />
          ))}
        </PartList>
      </div>
      <div className="flex shrink-0 flex-col gap-2 border-t border-edge bg-panel px-4 py-2.5 tablet:px-5">
        {conflict && <ChangeConflict conflict={conflict} onReload={() => onReload?.(conflict.latest)} />}
        {preview.error && !isNameTaken && <MutationError error={preview.error} />}
        <div className="flex gap-2.5">
          <Button type="submit" variant="primary" disabled={preview.isPending || conflict !== undefined}>
            {t(preview.isPending ? "alter.checking" : "alter.preview")}
          </Button>
          <Button onClick={() => void leave()}>{t("alter.cancel")}</Button>
        </div>
      </div>
    </form>
  );
}
