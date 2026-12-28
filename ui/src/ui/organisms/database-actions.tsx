import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  getListDatabaseSizesQueryKey,
  getListDatabasesQueryKey,
  getListSchemasQueryKey,
  useDeleteDatabases,
} from "@/client/api/generated/browse/browse";
import { type Connection, ErrorCode } from "@/client/api/generated/model";
import { queriesUnder } from "@/client/api/query-url";
import { formatBytes, formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { forgetDatabases } from "@/client/recent-databases";
import { CheckboxField } from "@/ui/molecules/checkbox-field";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";
import { Failures } from "@/ui/molecules/failures";
import { SelectionBar } from "@/ui/molecules/selection-bar";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { Button } from "@/ui/primitives/button";
import { cn } from "@/ui/utils";

type DatabaseRow = { name: string; totalBytes?: number | null };

type DatabaseActionsProps = {
  connection: Connection;
  databases: DatabaseRow[];
  onDeleted: (names: string[]) => void;
  onClear: () => void;
};

export function DatabaseActions({ connection, databases, onDeleted, onClear }: DatabaseActionsProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const queryClient = useQueryClient();
  const [asked, setAsked] = useState<DatabaseRow[]>();
  const [isClosing, setIsClosing] = useState(false);
  const [deleted, setDeleted] = useState<string[]>([]);
  const connectionId = connection.id;

  const { mutate, reset, isPending, error, data } = useDeleteDatabases({
    mutation: {
      onSuccess: ({ results }) => {
        const failed = new Set(results.filter((result) => result.error).map(({ database }) => database));
        const gone = results.map(({ database }) => database).filter((name) => !failed.has(name));
        for (const name of gone) {
          const [url] = getListSchemasQueryKey(connectionId, name);
          queryClient.removeQueries(queriesUnder(url.slice(0, url.lastIndexOf("/") + 1)));
        }
        forgetDatabases(connection, gone);
        onDeleted(gone);
        setDeleted((names) => [...names, ...gone]);
        setAsked((rows) => (failed.size > 0 ? rows?.filter(({ name }) => failed.has(name)) : undefined));
      },
      onSettled: () => {
        for (const getKey of [getListDatabasesQueryKey, getListDatabaseSizesQueryKey]) {
          void queryClient.invalidateQueries({ queryKey: getKey(connectionId), exact: true });
        }
      },
    },
  });

  const amountOf = (count: number) => ({ count, value: formatNumber(count, locale) });
  const done = deleted.length > 0 && t("browse.databases.delete.done", amountOf(deleted.length));
  if (databases.length === 0 && !done) return null;

  const failed = data?.results.filter((result) => result.error) ?? [];
  const isInUse = failed.some((result) => result.error?.code === ErrorCode.DATABASEIN_USE);
  const isCounted = (result: (typeof failed)[number]) =>
    result.error?.code === ErrorCode.DATABASEIN_USE && result.error.connections != null;
  const counted = failed.filter(isCounted);
  const refused = failed.filter((result) => !isCounted(result));
  const amount = asked && { ...amountOf(asked.length), name: asked[0]?.name ?? "" };
  const form = asked?.length === 1 ? "one" : "several";

  return (
    <div className="shrink-0 border-t border-edge bg-panel text-xs">
      <SelectionBar
        label={databases.length > 0 ? t("browse.databases.delete.selected", amountOf(databases.length)) : undefined}
        status={done && <span className={cn(databases.length > 0 && "max-tablet:hidden")}>{done}</span>}
        onClear={onClear}
        dangerousActions={
          <Button
            className="shrink-0 text-bin"
            onClick={() => {
              reset();
              setIsClosing(false);
              setDeleted([]);
              setAsked(databases);
            }}
          >
            {t("browse.databases.delete.ask", { count: databases.length })}
          </Button>
        }
      />
      {asked && amount && (
        <ConfirmDialog
          title={t(`browse.databases.delete.${form}.title`, amount)}
          description={t(`browse.databases.delete.${form}.text`, amount)}
          action={t(`browse.databases.delete.${form}.action`, amount)}
          cancel={t("browse.actions.cancel")}
          isDangerous
          isPending={isPending}
          error={
            error ? (
              <MutationError error={error} />
            ) : (
              refused.length > 0 && (
                <Failures
                  failures={refused.map(({ database, error }) => ({
                    name: database,
                    text: error ? t(`errors.${error.code}`) : undefined,
                    detail: error?.message,
                  }))}
                  label={(names) => t("browse.databases.delete.failed", { names })}
                />
              )
            )
          }
          typed={{
            label: t(`browse.databases.delete.${form}.type`, amount),
            expected: asked.length === 1 ? amount.name : String(asked.length),
          }}
          onConfirm={() =>
            mutate({
              connectionId,
              data: { databases: asked.map(({ name }) => name), closeConnections: isClosing },
            })
          }
          onCancel={() => setAsked(undefined)}
        >
          {deleted.length > 0 && (
            <p className="text-xs wrap-anywhere text-ok">
              {t("browse.databases.delete.deleted", { names: deleted.join(", ") })}
            </p>
          )}
          <ul className="max-h-48 overflow-auto rounded-[5px] border border-edge bg-ink px-3 py-1.5 font-mono text-xs">
            {asked.map(({ name, totalBytes }) => (
              <li key={name} className="flex justify-between gap-4 py-1">
                <span className="wrap-anywhere whitespace-pre-wrap">{name}</span>
                {totalBytes != null && (
                  <span className="shrink-0 text-muted tabular-nums">{formatBytes(totalBytes, locale)}</span>
                )}
              </li>
            ))}
          </ul>
          {(isInUse || isClosing) && (
            <div className="flex flex-col gap-1.5">
              <div role="alert" className="text-xs wrap-anywhere text-bin">
                {counted.map(({ database, error }) => (
                  <p key={database}>
                    {t("browse.databases.delete.inUse", { ...amountOf(error?.connections ?? 0), name: database })}
                  </p>
                ))}
              </div>
              <CheckboxField
                label={t(`browse.databases.delete.${form}.close`, amount)}
                hint={t("browse.databases.delete.closeHint")}
                checked={isClosing}
                onChange={setIsClosing}
              />
            </div>
          )}
        </ConfirmDialog>
      )}
    </div>
  );
}
