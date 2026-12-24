import { X } from "lucide-react";
import type { Dispatch } from "react";
import { useTranslation } from "react-i18next";
import type { FormProblem } from "@/client/alter/form-problems";
import type { ColumnForm, ColumnPair, ForeignKeyForm, FormAction } from "@/client/alter/table-form";
import { useListColumns, useListSchemas, useListTables } from "@/client/api/generated/browse/browse";
import { Field } from "@/ui/molecules/field";
import { PickField } from "@/ui/molecules/pick-field";
import { PartRow } from "@/ui/organisms/alter/part-row";
import type { SchemaAddress } from "@/client/paths";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";
import { Select } from "@/ui/primitives/select";

const ACTIONS = ["NO ACTION", "RESTRICT", "CASCADE", "SET NULL", "SET DEFAULT"];

type ForeignKeyRowProps = {
  foreignKey: ForeignKeyForm;
  address: SchemaAddress;
  tableName: string | null;
  columns: ColumnForm[];
  hasSchemas: boolean;
  nameProblem?: FormProblem;
  tableProblem?: FormProblem;
  columnsProblem?: FormProblem;
  dispatch: Dispatch<FormAction>;
};

export function ForeignKeyRow(props: ForeignKeyRowProps) {
  const { foreignKey, address, tableName, columns, hasSchemas, nameProblem, tableProblem, columnsProblem } = props;
  const { dispatch } = props;
  const { t } = useTranslation();
  const { connectionId, database, schema } = address;
  const { id, originalName, name, isSelf, referencedSchema, referencedTable, pairs } = foreignKey;
  const shownName = originalName ?? name;
  const schemas = useListSchemas(connectionId, database, { query: { enabled: hasSchemas } });
  const tables = useListTables(connectionId, database, referencedSchema);
  const target = useListColumns(connectionId, database, referencedSchema, referencedTable, {
    query: { enabled: !isSelf && referencedTable !== "" },
  });

  const change = (values: Partial<ForeignKeyForm>) => dispatch({ type: "change", list: "foreignKeys", id, values });
  const changePair = (position: number, values: Partial<ColumnPair>) =>
    change({ pairs: pairs.map((pair, index) => (index === position ? { ...pair, ...values } : pair)) });
  const withoutTargets = pairs.map((pair) => ({ ...pair, referenced: "" }));
  const problemText = (problem?: FormProblem) => problem && t(`alter.problem.${problem}`);

  const present = columns.filter((column) => !column.isRemoved && column.name);
  const nameOf = (column: string) => columns.find((other) => other.id === column)?.name ?? column;
  const idOf = (picked: string) => present.find((column) => column.name === picked)?.id ?? "";
  const own = present.map(({ name: value, type }) => ({ value, label: value, detail: type }));
  const others = target.data?.columns.map(({ name: value, type }) => ({ value, label: value, detail: type })) ?? [];
  const knownSchemas = schemas.data?.map((known) => known.name) ?? [];
  const schemaNames = knownSchemas.includes(referencedSchema) ? knownSchemas : [referencedSchema, ...knownSchemas];
  const isElsewhere = !hasSchemas && referencedSchema !== schema;
  const targetName = isElsewhere ? `${referencedSchema}.${referencedTable}` : referencedTable;
  const targets = (tables.data ?? [])
    .filter(({ kind }) => kind === "table" || kind === "partitionedTable")
    .filter((table) => referencedSchema !== schema || table.name !== tableName)
    .map((table) => ({ value: table.name, label: table.name }));

  return (
    <PartRow
      label={t("alter.foreignKey", { name: shownName || t("alter.unnamed") })}
      name={shownName}
      isRemoved={foreignKey.isRemoved}
      className="tablet:grid-cols-2 desktop:grid-cols-4"
      onRemove={() => dispatch({ type: "remove", list: "foreignKeys", id })}
      onRestore={() => dispatch({ type: "restore", list: "foreignKeys", id })}
    >
      {hasSchemas && (
        <Field label={t("alter.schema")}>
          {(control) => (
            <Select
              {...control}
              value={referencedSchema}
              onChange={({ target: { value } }) =>
                change({ referencedSchema: value, referencedTable: "", isSelf: false, pairs: withoutTargets })
              }
            >
              {schemaNames.map((known) => (
                <option key={known}>{known}</option>
              ))}
            </Select>
          )}
        </Field>
      )}
      <Field label={t("alter.referencedTable")} error={problemText(tableProblem)}>
        {(control) => (
          <PickField
            {...control}
            label={t("alter.referencedTable")}
            value={isSelf ? t("alter.thisTable") : targetName}
            placeholder={t("alter.chooseTable")}
            findLabel={t("alter.findTable")}
            noMatch={t("alter.noTable")}
            items={targets}
            first={
              referencedSchema === schema
                ? {
                    label: t("alter.thisTable"),
                    onPick: () => change({ isSelf: true, referencedTable: "", pairs: withoutTargets }),
                  }
                : undefined
            }
            onPick={(table) => change({ isSelf: false, referencedTable: table, pairs: withoutTargets })}
          />
        )}
      </Field>
      <Rule label={t("alter.onDelete")} value={foreignKey.onDelete} onChange={(onDelete) => change({ onDelete })} />
      <Rule label={t("alter.onUpdate")} value={foreignKey.onUpdate} onChange={(onUpdate) => change({ onUpdate })} />
      <Field label={t("alter.optionalName")} error={problemText(nameProblem)}>
        {(control) => <Input {...control} value={name} onChange={(event) => change({ name: event.target.value })} />}
      </Field>
      <div className="flex min-w-0 flex-col gap-2 tablet:col-span-full desktop:col-span-3">
        {pairs.map(({ column, referenced }, position) => (
          <div key={position} className="flex items-end gap-2">
            <div className="grid min-w-0 flex-1 grid-cols-2 gap-2">
              <Field label={t("alter.ownColumn")}>
                {(control) => (
                  <PickField
                    {...control}
                    aria-invalid={columnsProblem && true}
                    label={t("alter.ownColumn")}
                    value={nameOf(column)}
                    placeholder={t("alter.chooseColumn")}
                    findLabel={t("alter.findColumn")}
                    noMatch={t("alter.noColumn")}
                    items={own}
                    onPick={(picked) => changePair(position, { column: idOf(picked) })}
                  />
                )}
              </Field>
              <Field label={t("alter.referencedColumn")}>
                {(control) => (
                  <PickField
                    {...control}
                    aria-invalid={columnsProblem && true}
                    label={t("alter.referencedColumn")}
                    value={isSelf ? nameOf(referenced) : referenced}
                    placeholder={t("alter.chooseColumn")}
                    findLabel={t("alter.findColumn")}
                    noMatch={t("alter.noColumn")}
                    items={isSelf ? own : others}
                    onPick={(picked) => changePair(position, { referenced: isSelf ? idOf(picked) : picked })}
                  />
                )}
              </Field>
            </div>
            <Button
              aria-label={t("alter.removePair")}
              title={t("alter.removePair")}
              disabled={pairs.length === 1}
              onClick={() => change({ pairs: pairs.toSpliced(position, 1) })}
              className="desktop:h-[34px]"
            >
              <X aria-hidden className="size-3.5" />
            </Button>
          </div>
        ))}
        {columnsProblem && (
          <p role="alert" className="text-xs text-bin">
            {problemText(columnsProblem)}
          </p>
        )}
        <Button
          variant="link"
          className="self-start"
          onClick={() => change({ pairs: [...pairs, { column: "", referenced: "" }] })}
        >
          {t("alter.addPair")}
        </Button>
      </div>
    </PartRow>
  );
}

function Rule({ label, value, onChange }: { label: string; value: string; onChange: (value: string) => void }) {
  return (
    <Field label={label}>
      {(control) => (
        <Select {...control} value={value} onChange={(event) => onChange(event.target.value)}>
          {ACTIONS.map((action) => (
            <option key={action}>{action}</option>
          ))}
        </Select>
      )}
    </Field>
  );
}
