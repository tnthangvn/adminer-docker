import { keepPreviousData, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  getGetDatabaseOptionsQueryKey,
  getListDatabaseSizesQueryKey,
  getListDatabasesQueryKey,
  getPreviewDatabaseQueryKey,
  useCreateDatabase,
  useGetDatabaseOptions,
  usePreviewDatabase,
} from "@/client/api/generated/browse/browse";
import type { Connection } from "@/client/api/generated/model";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { EMPTY_FORM, toDraft } from "@/client/new-database/database-form";
import { findNameProblem, type NameProblem, quotedName } from "@/client/new-database/name-check";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";
import { Field } from "@/ui/molecules/field";
import { MoreOptions } from "@/ui/organisms/new-database/more-options";
import { SqlBlock } from "@/ui/organisms/structure/sql-block";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { Input } from "@/ui/primitives/input";

type NewDatabaseProps = { connection: Connection; onCreated: (name: string) => void; onClose: () => void };

export function NewDatabase({ connection, onCreated, onClose }: NewDatabaseProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [form, setForm] = useState(EMPTY_FORM);
  const [isTouched, setIsTouched] = useState(false);
  const { id: connectionId, system } = connection;
  const options = useGetDatabaseOptions(connectionId);
  const problem = findNameProblem(form.name, system, options.data);
  const quoted = problem ? undefined : quotedName(form.name, system);
  const draft = toDraft(form, system);
  const preview = usePreviewDatabase(connectionId, draft, {
    query: { enabled: !problem, placeholderData: keepPreviousData },
  });
  const statement = problem ? undefined : preview.data?.statement;

  const refresh = (keys: readonly (readonly unknown[])[]) => {
    for (const queryKey of keys) void queryClient.invalidateQueries({ queryKey, exact: true });
  };
  const create = useCreateDatabase({
    mutation: {
      onSuccess: ({ name }) => {
        refresh([
          getListDatabasesQueryKey(connectionId),
          getListDatabaseSizesQueryKey(connectionId),
          getGetDatabaseOptionsQueryKey(connectionId),
        ]);
        onCreated(name);
      },
      onError: () =>
        refresh([getGetDatabaseOptionsQueryKey(connectionId), getPreviewDatabaseQueryKey(connectionId, draft)]),
    },
  });
  const error = create.error ?? (problem ? null : preview.error);
  const change = (next: typeof form) => {
    if (create.error) create.reset();
    setForm(next);
  };
  const confirm = () => {
    setIsTouched(true);
    if (problem || !statement || preview.isPlaceholderData || preview.error) return;
    create.mutate({ connectionId, data: { ...draft, expectedStatement: statement } });
  };

  return (
    <ConfirmDialog
      title={t("browse.databases.create.title")}
      description={t("browse.databases.create.text")}
      action={t(create.isPending ? "browse.databases.create.creating" : "browse.databases.create.action")}
      cancel={t("browse.actions.cancel")}
      isPending={create.isPending}
      error={error && <MutationError error={error} />}
      onConfirm={confirm}
      onCancel={onClose}
    >
      <div className="flex flex-col gap-1.5">
        <Field
          label={t("browse.databases.create.name")}
          error={isTouched && problem && <NameProblemText problem={problem} />}
        >
          {(control) => (
            <Input
              {...control}
              autoFocus
              value={form.name}
              onChange={(event) => {
                setIsTouched(true);
                change({ ...form, name: event.target.value });
              }}
            />
          )}
        </Field>
        {quoted && (
          <p role="status" className="text-xs wrap-anywhere whitespace-pre-wrap text-muted">
            {t("browse.databases.create.quoted", { name: quoted })}
          </p>
        )}
      </div>
      <MoreOptions form={form} options={options} system={system} onChange={change} />
      {statement ? (
        <SqlBlock title={t("browse.databases.create.statement")} sql={statement} />
      ) : (
        form.name === "" && <p className="text-xs text-muted">{t("browse.databases.create.statementHint")}</p>
      )}
    </ConfirmDialog>
  );
}

function NameProblemText({ problem }: { problem: NameProblem }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  if (!("limit" in problem)) return t(`browse.databases.create.problem.${problem.kind}`);
  const length = formatNumber(problem.length, locale);
  return t(`browse.databases.create.problem.${problem.kind}`, { length, limit: problem.limit });
}
