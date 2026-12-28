import { type ReactNode, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import { type Connection, System } from "@/client/api/generated/model";
import { useErrorText } from "@/client/hooks/use-error-text";
import { type SqlPlace, type SqlRequest, useSqlRun } from "@/client/hooks/use-sql-run";
import { marksOf } from "@/client/sql/results";
import { splitStatements } from "@/client/sql/statements";
import { ErrorState } from "@/ui/molecules/error-state";
import { SqlResults } from "@/ui/organisms/sql-editor/sql-results";
import { SqlWorkspace } from "@/ui/organisms/sql-editor/sql-workspace";
import type { SqlMark, SqlTable } from "@/ui/organisms/sql-editor/types";
import { SqlBlock } from "@/ui/organisms/structure/sql-block";

const NO_MARKS: SqlMark[] = [];

type SqlRunnerProps = {
  connection: Connection;
  target: SqlPlace;
  scope: string;
  place: string;
  tables: SqlTable[];
  header?: (isBusy: boolean) => ReactNode;
};

export function SqlRunner({ connection, target, scope, place, tables, header }: SqlRunnerProps) {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const { mutate, cancel, reset, isPending, isCancelling, data, error, variables } = useSqlRun(target);
  const [hasSeveral, setHasSeveral] = useState(false);
  const marks = useMemo(() => (data?.kind === "run" ? marksOf(data.request, data.results) : NO_MARKS), [data]);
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
      scope={scope}
      system={system}
      place={place}
      tables={tables}
      activity={isCancelling ? "cancelling" : isPending ? "running" : "idle"}
      marks={marks}
      header={header?.(isPending)}
      isServerLevel={header !== undefined}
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
