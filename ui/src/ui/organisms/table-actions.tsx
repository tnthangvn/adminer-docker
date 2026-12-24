import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import { getListTablesQueryKey, useRunTableAction } from "@/client/api/generated/browse/browse";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { ActionKind, type ActionResult, System, type Table } from "@/client/api/generated/model";
import { queriesUnder } from "@/client/api/query-url";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { schemaPagePath } from "@/client/paths";
import { CheckboxField } from "@/ui/molecules/checkbox-field";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";
import { ErrorDetail } from "@/ui/molecules/error-detail";
import { MoveTables } from "@/ui/organisms/alter/move-tables";
import type { ExportPageState } from "@/ui/organisms/export-form/schema-export";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { Button } from "@/ui/primitives/button";

type DangerousAction = "truncate" | "drop";
const isDangerous = (action: ActionKind): action is DangerousAction =>
  action === ActionKind.truncate || action === ActionKind.drop;

type TableActionsProps = {
  address: { connectionId: string; database: string; schema: string };
  tables: Table[];
  onClear: () => void;
};

export function TableActions({ address, tables, onClear }: TableActionsProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [asked, setAsked] = useState<DangerousAction>();
  const [isCascading, setIsCascading] = useState(false);
  const [isMoving, setIsMoving] = useState(false);
  const [done, setDone] = useState<string>();
  const { connectionId, database, schema } = address;
  const { data: connection } = useGetConnection(connectionId);
  const canMove = connection?.capabilities?.alter && connection.capabilities.schemas;
  const isMysql = connection?.system === System.mysql;
  const isSqlite = connection?.system === System.sqlite;
  const vacuum = isMysql ? "optimize" : isSqlite ? "vacuumFile" : "vacuum";

  const { mutate, reset, isPending, error, data, variables } = useRunTableAction({
    mutation: {
      onSuccess: ({ results }, { data: { action } }) => {
        const [url] = getListTablesQueryKey(connectionId, database, schema);
        void queryClient.invalidateQueries(queriesUnder(url));
        if (results.some((result) => result.error)) return;
        const amount = { count: results.length, value: formatNumber(results.length, locale) };
        setDone(t(`browse.actions.done.${action === ActionKind.vacuum ? vacuum : action}`, amount));
        setAsked(undefined);
        onClear();
      },
    },
  });

  const names = tables.map(({ name }) => name);
  const amount = { count: names.length, value: formatNumber(names.length, locale), name: names[0] ?? "" };
  const failed = data?.results.filter((result) => result.error) ?? [];
  const run = (action: ActionKind) => {
    setDone(undefined);
    mutate({ connectionId, database, schema, data: { action, tables: names, cascade: isCascading } });
  };
  const ask = (action: DangerousAction) => {
    reset();
    setDone(undefined);
    setIsCascading(false);
    setAsked(action);
  };
  const problem = error ? <MutationError error={error} /> : failed.length > 0 && <Failures results={failed} />;
  const isMaintaining = variables !== undefined && !isDangerous(variables.data.action);

  if (names.length === 0 && !done) return null;

  return (
    <div className="shrink-0 border-t border-edge bg-panel text-xs">
      {isMaintaining && problem && (
        <div role="alert" className="max-h-40 overflow-auto px-4 pt-2.5 text-bin tablet:px-5">
          {problem}
        </div>
      )}
      <div className="flex min-h-[50px] items-center gap-2 px-4 py-2 max-tablet:overflow-x-auto max-tablet:[scrollbar-width:none] tablet:px-5">
        {names.length > 0 && (
          <>
            <span className="mr-2 shrink-0 font-medium text-here">{t("browse.actions.selected", amount)}</span>
            <Button className="shrink-0" disabled={isPending} onClick={() => run(ActionKind.analyze)}>
              Analyze
            </Button>
            <Button className="shrink-0" disabled={isPending} onClick={() => run(ActionKind.vacuum)}>
              {isMysql ? "Optimize" : isSqlite ? t("browse.actions.vacuumFile") : "Vacuum"}
            </Button>
            <Button
              className="shrink-0"
              onClick={() =>
                void navigate(schemaPagePath(address, "export"), {
                  state: { tables: names } satisfies ExportPageState,
                })
              }
            >
              {t("transfer.export.menu")}
            </Button>
            {canMove && (
              <Button className="shrink-0" disabled={isPending} onClick={() => setIsMoving(true)}>
                {t("alter.move.action")}
              </Button>
            )}
            <Button variant="link" className="shrink-0" onClick={onClear}>
              {t("browse.actions.clear")}
            </Button>
          </>
        )}
        <span role="status" className="shrink-0 text-ok">
          {isPending && isMaintaining ? <span className="text-muted">{t("browse.actions.running")}</span> : done}
        </span>
        {names.length > 0 && (
          <>
            <Button className="ml-auto shrink-0 text-bin" disabled={isPending} onClick={() => ask("truncate")}>
              Truncate…
            </Button>
            <Button className="shrink-0 text-bin" disabled={isPending} onClick={() => ask("drop")}>
              Drop…
            </Button>
          </>
        )}
      </div>
      {isMoving && names.length > 0 && (
        <MoveTables
          address={address}
          names={names}
          onMoved={(toSchema) => {
            setDone(t("alter.move.done", { count: names.length, schema: toSchema }));
            setIsMoving(false);
            onClear();
          }}
          onCancel={() => setIsMoving(false)}
        />
      )}
      {asked && names.length > 0 && (
        <ConfirmDialog
          key={asked}
          title={t(`browse.actions.${asked}Title`, amount)}
          description={t(`browse.actions.${asked}Text`, amount)}
          action={t(`browse.actions.${asked}Action`, amount)}
          cancel={t("browse.actions.cancel")}
          isDangerous
          isPending={isPending}
          error={problem}
          typed={{
            label: t("browse.actions.type", { ...amount, text: names.length === 1 ? names[0] : String(names.length) }),
            expected: names.length === 1 ? (names[0] ?? "") : String(names.length),
          }}
          onConfirm={() => run(asked)}
          onCancel={() => setAsked(undefined)}
        >
          {names.length > 1 && (
            <p className="max-h-28 overflow-auto font-mono text-xs wrap-anywhere text-muted">{names.join(", ")}</p>
          )}
          {!isSqlite && (
            <CheckboxField
              label={t(isMysql && asked === "drop" ? "browse.actions.dropKeys" : `browse.actions.${asked}Cascade`)}
              hint={t(
                isMysql && asked === "drop" ? "browse.actions.dropKeysHint" : `browse.actions.${asked}CascadeHint`,
              )}
              checked={isCascading}
              onChange={setIsCascading}
            />
          )}
        </ConfirmDialog>
      )}
    </div>
  );
}

function Failures({ results }: { results: ActionResult[] }) {
  const { t } = useTranslation();
  const messages = [...new Set(results.map(({ error }) => error))];

  return messages.map((message) => {
    const tables = results.filter(({ error }) => error === message).map(({ table }) => table);
    return (
      <div key={message}>
        {t("browse.actions.failed", { tables: tables.join(", ") })}
        <ErrorDetail>{message}</ErrorDetail>
      </div>
    );
  });
}
