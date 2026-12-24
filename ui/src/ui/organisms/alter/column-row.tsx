import { memo, useId, type ComponentProps, type Dispatch } from "react";
import { useTranslation } from "react-i18next";
import type { FormProblem } from "@/client/alter/form-problems";
import type { ColumnForm, FormAction } from "@/client/alter/table-form";
import { Field } from "@/ui/molecules/field";
import { SuggestInput } from "@/ui/molecules/suggest-input";
import { PartRow } from "@/ui/organisms/alter/part-row";
import { Checkbox } from "@/ui/primitives/checkbox";
import { Input } from "@/ui/primitives/input";
import { Select } from "@/ui/primitives/select";
import { cn } from "@/ui/utils";

const GRID = "tablet:grid-cols-2 desktop:grid-cols-[minmax(0,4fr)_minmax(0,5fr)_44px_84px_minmax(0,6fr)_minmax(0,4fr)]";
const HIDDEN_LABEL = "desktop:sr-only";
const KINDS = ["none", "value", "expression"] as const;

type Items = ComponentProps<typeof SuggestInput>["items"];
type ColumnRowProps = {
  column: ColumnForm;
  types: Items;
  functions: Items;
  isInPrimaryKey: boolean;
  hasComments: boolean;
  nameProblem?: FormProblem;
  typeProblem?: FormProblem;
  defaultProblem?: FormProblem;
  identityProblem?: FormProblem;
  dispatch: Dispatch<FormAction>;
};

export const ColumnRow = memo(function ColumnRow(props: ColumnRowProps) {
  const { column, types, functions, isInPrimaryKey, hasComments, nameProblem, typeProblem, defaultProblem } = props;
  const { identityProblem, dispatch } = props;
  const { t } = useTranslation();
  const identityErrorId = useId();
  const { id, originalName, name, type, nullable, defaultKind, defaultText, identity, comment, isComputed } = column;
  const isRequired = identity || isInPrimaryKey;
  const change = (values: Partial<ColumnForm>) => dispatch({ type: "change", list: "columns", id, values });
  const textOf = (problem?: FormProblem) => problem && t(`alter.problem.${problem}`);
  const shownName = originalName ?? name;

  return (
    <PartRow
      label={t("alter.column", { name: shownName || t("alter.unnamed") })}
      name={shownName}
      isRemoved={column.isRemoved}
      className={GRID}
      onRemove={() => dispatch({ type: "remove", list: "columns", id })}
      onRestore={() => dispatch({ type: "restore", list: "columns", id })}
    >
      <Field label={t("alter.name")} labelClassName={HIDDEN_LABEL} error={textOf(nameProblem)}>
        {(control) => <Input {...control} value={name} onChange={(event) => change({ name: event.target.value })} />}
      </Field>
      <Field label={t("alter.type")} labelClassName={HIDDEN_LABEL} error={textOf(typeProblem)}>
        {(control) => (
          <SuggestInput
            {...control}
            value={type}
            onValueChange={(next) => change({ type: next })}
            items={types}
            openLabel={t("alter.chooseType")}
            findLabel={t("alter.findType")}
            noMatch={t("alter.noType")}
          />
        )}
      </Field>
      <Tick
        label={t("alter.nullable")}
        checked={nullable && !isRequired}
        disabled={isRequired}
        onChange={(isChecked) => change({ nullable: isChecked })}
      />
      <Tick
        label={t("alter.identity")}
        checked={identity}
        disabled={isComputed}
        errorId={identityProblem && identityErrorId}
        onChange={(isChecked) =>
          change(isChecked ? { identity: true, defaultKind: "none", defaultText: "" } : { identity: false })
        }
      />
      {isComputed ? (
        <p className="self-center font-mono text-xs text-muted wrap-anywhere">
          {t("alter.computed", { sql: defaultText })}
        </p>
      ) : (
        <div className="grid grid-cols-[minmax(0,2fr)_minmax(0,3fr)] gap-2">
          <Field label={t("alter.default")} labelClassName={HIDDEN_LABEL}>
            {(control) => (
              <Select
                {...control}
                value={defaultKind}
                disabled={identity}
                onChange={({ target }) => {
                  const kind = KINDS.find((known) => known === target.value);
                  if (kind) change(kind === "none" ? { defaultKind: kind, defaultText: "" } : { defaultKind: kind });
                }}
              >
                {KINDS.map((kind) => (
                  <option key={kind} value={kind}>
                    {t(`alter.defaultKind.${kind}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          {defaultKind !== "none" && (
            <Field label={t("alter.defaultValue")} labelClassName={HIDDEN_LABEL} error={textOf(defaultProblem)}>
              {(control) =>
                defaultKind === "value" ? (
                  <Input
                    {...control}
                    value={defaultText}
                    onChange={(event) => change({ defaultText: event.target.value })}
                  />
                ) : (
                  <SuggestInput
                    {...control}
                    value={defaultText}
                    onValueChange={(next) => change({ defaultText: next })}
                    items={functions}
                    openLabel={t("alter.chooseFunction")}
                    findLabel={t("alter.findFunction")}
                    noMatch={t("alter.noFunction")}
                  />
                )
              }
            </Field>
          )}
        </div>
      )}
      {hasComments && (
        <Field label={t("alter.comment")} labelClassName={HIDDEN_LABEL}>
          {(control) => (
            <Input
              {...control}
              className="font-sans"
              value={comment}
              onChange={(event) => change({ comment: event.target.value })}
            />
          )}
        </Field>
      )}
      {identityProblem && (
        <p id={identityErrorId} role="alert" className="col-span-full text-xs text-bin">
          {textOf(identityProblem)}
        </p>
      )}
    </PartRow>
  );
});

export function ColumnHeader({ hasComments }: { hasComments: boolean }) {
  const { t } = useTranslation();
  return (
    <div
      aria-hidden
      className={cn(
        "grid gap-2 border-b border-edge px-5 pr-[62px] pb-1.5 text-xs text-muted max-desktop:hidden",
        GRID,
      )}
    >
      <span>{t("alter.name")}</span>
      <span>{t("alter.type")}</span>
      <span>{t("alter.nullable")}</span>
      <span>{t("alter.identity")}</span>
      <span>{t("alter.default")}</span>
      {hasComments && <span>{t("alter.comment")}</span>}
    </div>
  );
}

type TickProps = {
  label: string;
  checked: boolean;
  disabled: boolean;
  errorId?: string;
  onChange: (isChecked: boolean) => void;
};

function Tick({ label, checked, disabled, errorId, onChange }: TickProps) {
  return (
    <label className="flex min-h-11 items-center gap-2 text-xs desktop:min-h-[34px]">
      <Checkbox
        checked={checked}
        disabled={disabled}
        aria-invalid={errorId ? true : undefined}
        aria-describedby={errorId}
        onChange={(event) => onChange(event.target.checked)}
      />
      <span className={HIDDEN_LABEL}>{label}</span>
    </label>
  );
}
