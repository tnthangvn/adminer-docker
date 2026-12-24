import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useListTables } from "@/client/api/generated/browse/browse";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { useGetSchemaGraph } from "@/client/api/generated/schema/schema";
import { System } from "@/client/api/generated/model";
import { errorCodeOf } from "@/client/api/error-code";
import { useErrorText } from "@/client/hooks/use-error-text";
import { type SqlRequest, useSqlRun } from "@/client/hooks/use-sql-run";
import type { SchemaAddress } from "@/client/paths";
import { marksOf } from "@/client/sql/results";
import { splitStatements } from "@/client/sql/statements";
import { ErrorState } from "@/ui/molecules/error-state";
import { SqlResults } from "@/ui/organisms/sql-editor/sql-results";
import { SqlWorkspace } from "@/ui/organisms/sql-editor/sql-workspace";
import type { SqlMark } from "@/ui/organisms/sql-editor/types";
import { SqlBlock } from "@/ui/organisms/structure/sql-block";

const NO_MARKS: SqlMark[] = [];

export function SqlConsole({ address }: { address: SchemaAddress }) {
  const { connectionId, database, schema } = address;
  const { t } = useTranslation();
  const errorText = useErrorText();
  const { data: connection } = useGetConnection(connectionId);
  const { data: tables } = useListTables(connectionId, database, schema);
  const { data: graph } = useGetSchemaGraph(connectionId, database, schema);
  const { mutate, cancel, reset, isPending, isCancelling, data, error, variables } = useSqlRun(address);
  const [hasSeveral, setHasSeveral] = useState(false);

  const suggested = useMemo(() => {
    const columns = new Map(graph?.tables.map((table) => [table.name, table.columns.map(({ name }) => name)]));
    return (tables ?? []).map(({ name }) => ({ name, columns: columns.get(name) ?? [] }));
  }, [tables, graph]);
  const marks = useMemo(() => (data?.kind === "run" ? marksOf(data.request, data.results) : NO_MARKS), [data]);

  if (!connection) return null;
  const { system } = connection;

  const start = (request: SqlRequest) => {
    const isRefused = request.kind === "explain" && splitStatements(request.sql, system).length > 1;
    setHasSeveral(isRefused);
    if (isRefused) reset();
    else mutate(request);
  };
  const isCancelled = error && errorCodeOf(error) === "QUERY.CANCELLED";
  const mayHaveChanges = variables?.kind === "run" && !variables.transaction;

  return (
    <SqlWorkspace
      scope={[connection.via, connection.server, database].filter(Boolean).join("/")}
      system={system}
      place={connection.capabilities?.schemas === false ? database : schema}
      tables={suggested}
      activity={isCancelling ? "cancelling" : isPending ? "running" : "idle"}
      marks={marks}
      onRun={(request) => start({ kind: "run", ...request })}
      onExplain={(request) => start({ kind: "explain", ...request })}
      onCancel={cancel}
    >
      {data?.kind === "run" && (
        <SqlResults
          results={data.results}
          isTransaction={data.request.transaction}
          hasOpenTransaction={data.openTransaction}
          commitsItself={system === System.mysql}
        />
      )}
      {(data?.kind === "explain" || error || hasSeveral || isPending) && (
        <div className="p-4">
          {data?.kind === "explain" && <SqlBlock title={t("query.plan")} sql={data.plan} />}
          {isPending && <p className="text-muted">{t("query.running")}</p>}
          {hasSeveral && <p role="alert">{t("query.explainOne")}</p>}
          {isCancelled && (
            <p role="alert">
              {errorText(error)}{" "}
              {mayHaveChanges && splitStatements(variables.sql, system).length > 1 && t("query.cancelledHint")}
            </p>
          )}
          {error && !isCancelled && (
            <ErrorState title={t("query.failed")} detail={error.info?.error?.message}>
              {errorText(error)}
            </ErrorState>
          )}
        </div>
      )}
    </SqlWorkspace>
  );
}
