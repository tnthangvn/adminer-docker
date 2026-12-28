import type { UseQueryResult } from "@tanstack/react-query";
import { ChevronRight } from "lucide-react";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { type DatabaseOptions, System } from "@/client/api/generated/model";
import type { ApiError } from "@/client/api/request";
import {
  BARE_TEMPLATE,
  changesLocale,
  chooseEncoding,
  chooseTemplate,
  collationsFor,
  copiesLocale,
  type DatabaseForm,
  defaultLocale,
  templateOf,
} from "@/client/new-database/database-form";
import { Field } from "@/ui/molecules/field";
import { SearchSelect } from "@/ui/molecules/search-select";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { Button } from "@/ui/primitives/button";
import { cn } from "@/ui/utils";

type MoreOptionsProps = {
  form: DatabaseForm;
  options: UseQueryResult<DatabaseOptions, ApiError>;
  system: System;
  onChange: (form: DatabaseForm) => void;
};

export function MoreOptions({ form, options, system, onChange }: MoreOptionsProps) {
  const { t } = useTranslation();
  const id = useId();
  const [isOpen, setIsOpen] = useState(false);

  return (
    <div className="flex flex-col gap-3">
      <button
        type="button"
        aria-expanded={isOpen}
        aria-controls={isOpen ? id : undefined}
        onClick={() => setIsOpen(!isOpen)}
        className="-ml-1 flex h-11 items-center gap-1 self-start rounded-[4px] pr-1 text-sm text-link hover:underline tablet:h-9 tablet:text-[13px] desktop:h-6 desktop:text-xs"
      >
        <ChevronRight aria-hidden className={cn("size-4 motion-safe:transition-transform", isOpen && "rotate-90")} />
        {t("browse.databases.create.more")}
      </button>
      {isOpen && (
        <div id={id} className="flex flex-col gap-3">
          {options.data ? (
            <OptionFields form={form} options={options.data} system={system} onChange={onChange} />
          ) : options.error ? (
            <div className="flex flex-col items-start gap-2">
              <p className="text-xs">{t("browse.databases.create.optionsFailed")}</p>
              <MutationError error={options.error} />
              <Button disabled={options.isFetching} onClick={() => void options.refetch()}>
                {t("app.retry")}
              </Button>
            </div>
          ) : (
            <p role="status" className="text-xs text-muted">
              {t("app.loading")}
            </p>
          )}
        </div>
      )}
    </div>
  );
}

type OptionFieldsProps = Omit<MoreOptionsProps, "options"> & { options: DatabaseOptions };

function OptionFields({ form, options, system, onChange }: OptionFieldsProps) {
  const { t } = useTranslation();
  const isPostgresql = system === System.postgresql;
  const template = templateOf(form, options);
  const standard = defaultLocale(form, options);
  const isCopy = copiesLocale(form);
  const defaultTemplate = options.defaultTemplate ?? "";
  const collations = collationsFor(form, options);
  const sameCtype = form.collation
    ? t("browse.databases.create.sameAsCollation", { value: form.collation })
    : t("browse.databases.create.default", { value: standard.ctype });
  const choicesOf = (names: string[], value: string) => [
    { value: "", label: t("browse.databases.create.default", { value }) },
    ...names.filter((name) => name !== value).map((name) => ({ value: name, label: name })),
  ];

  return (
    <>
      <p className="text-xs text-muted">{t("browse.databases.create.moreHint")}</p>
      {isPostgresql && (
        <div className="grid gap-3 tablet:grid-cols-2">
          <Field label={t("browse.databases.create.owner")}>
            {(control) => (
              <SearchSelect
                {...control}
                value={form.owner}
                options={choicesOf(options.owners, options.defaultOwner ?? "")}
                onChange={(owner) => onChange({ ...form, owner })}
              />
            )}
          </Field>
          <Field label={t("browse.databases.create.template")}>
            {(control) => (
              <SearchSelect
                {...control}
                value={form.template}
                options={choicesOf(
                  options.templates.map(({ name }) => name),
                  form.template ? defaultTemplate : template,
                )}
                onChange={(next) => onChange(chooseTemplate(form, next))}
              />
            )}
          </Field>
        </div>
      )}
      <div className="grid gap-3 tablet:grid-cols-2">
        <Field label={t(`browse.databases.create.${isPostgresql ? "encoding" : "characterSet"}`)}>
          {(control) => (
            <SearchSelect
              {...control}
              disabled={isCopy}
              value={form.encoding}
              options={choicesOf(
                options.encodings.map(({ name }) => name),
                standard.encoding,
              )}
              onChange={(encoding) => onChange(chooseEncoding(form, encoding, options))}
            />
          )}
        </Field>
        <Field label={t("browse.databases.create.collation")}>
          {(control) => (
            <SearchSelect
              {...control}
              disabled={isCopy}
              value={form.collation}
              options={choicesOf(collations, standard.collation)}
              onChange={(collation) => onChange({ ...form, collation })}
            />
          )}
        </Field>
        {isPostgresql && (
          <Field label={t("browse.databases.create.ctype")}>
            {(control) => (
              <SearchSelect
                {...control}
                disabled={isCopy}
                value={form.ctype}
                options={[
                  { value: "", label: sameCtype },
                  ...collations
                    .filter((name) => name !== (form.collation || standard.ctype))
                    .map((name) => ({ value: name, label: name })),
                ]}
                onChange={(ctype) => onChange({ ...form, ctype })}
              />
            )}
          </Field>
        )}
      </div>
      {isCopy ? (
        <p className="text-xs text-muted">{t("browse.databases.create.copiedLocale", { name: form.template })}</p>
      ) : (
        isPostgresql &&
        changesLocale(form) &&
        form.template !== BARE_TEMPLATE && (
          <p role="status" className="text-xs text-muted">
            {t("browse.databases.create.bareTemplate", { name: defaultTemplate })}
          </p>
        )
      )}
    </>
  );
}
