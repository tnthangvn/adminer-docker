import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { getListDatabasesQueryKey } from "@/client/api/generated/browse/browse";
import { getGetConnectionUrl } from "@/client/api/generated/connection/connection";
import type { QueryResults } from "@/client/api/generated/model";
import {
  cancelQuery,
  cancelServerQuery,
  explainQuery,
  explainServerQuery,
  getGetQueryPlaceQueryKey,
  runQuery,
  runServerQuery,
} from "@/client/api/generated/query/query";
import { queriesUnder } from "@/client/api/query-url";
import type { ApiError } from "@/client/api/request";

export type SqlPlace = { connectionId: string; database?: string; schema?: string };
export type RunRequest = {
  sql: string;
  from: number;
  rowLimit: number;
  stopOnError: boolean;
  transaction: boolean;
};
export type ExplainRequest = { sql: string; from: number; analyze: boolean };
export type SqlRequest = ({ kind: "run" } & RunRequest) | ({ kind: "explain" } & ExplainRequest);
export type SqlAnswer = ({ kind: "run"; request: RunRequest } & QueryResults) | { kind: "explain"; plan: string };

const cancelled = (): ApiError =>
  Object.assign(new Error(), { status: 409, info: { error: { code: "QUERY.CANCELLED" as const, message: "" } } });

const newQueryId = () =>
  Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, "0")).join("");

export function useSqlRun({ connectionId, database, schema }: SqlPlace) {
  const queryClient = useQueryClient();
  const running = useRef<{ queryId: string; controller: AbortController }>(null);
  useEffect(() => () => running.current?.controller.abort(), []);

  const refresh = () => {
    void queryClient.invalidateQueries(queriesUnder(`${getGetConnectionUrl(connectionId)}/database`));
    if (schema !== undefined) return;
    const listed = { queryKey: getListDatabasesQueryKey(connectionId), exact: true };
    void queryClient.invalidateQueries({ ...listed, refetchType: "all" });
    void queryClient.invalidateQueries({ queryKey: getGetQueryPlaceQueryKey(connectionId), exact: true });
  };

  const run = useMutation<SqlAnswer, ApiError, SqlRequest>({
    gcTime: 0,
    mutationFn: async (request) => {
      const queryId = newQueryId();
      const controller = new AbortController();
      const { signal } = controller;
      running.current = { queryId, controller };
      if (request.kind === "explain") {
        const { sql, analyze } = request;
        try {
          const body = { schema, sql, analyze };
          const { plan } = await (database === undefined
            ? explainServerQuery(connectionId, body, { signal })
            : explainQuery(connectionId, database, body, { signal }));
          return { kind: "explain", plan };
        } catch (error) {
          throw signal.aborted ? cancelled() : error;
        }
      }
      const { sql, rowLimit, stopOnError, transaction } = request;
      const body = { queryId, schema, sql, rowLimit, stopOnError, transaction };
      const results = await (database === undefined
        ? runServerQuery(connectionId, body, { signal })
        : runQuery(connectionId, database, body, { signal }));
      return { kind: "run", request, ...results };
    },
    onSuccess: (answer) => {
      if (answer.kind === "run" && answer.results.some(({ columns }) => !columns)) refresh();
    },
    onError: (_, { kind }) => {
      if (kind === "run") refresh();
    },
  });
  const cancel = useMutation<void, ApiError, string>({
    mutationFn: (queryId) =>
      database === undefined ? cancelServerQuery(connectionId, queryId) : cancelQuery(connectionId, database, queryId),
  });

  const { reset } = run;
  useEffect(() => reset, [reset, database]);

  return {
    ...run,
    isCancelling: run.isPending && cancel.isPending,
    cancel: () => {
      if (!running.current) return;
      if (run.variables?.kind === "explain") running.current.controller.abort();
      else cancel.mutate(running.current.queryId);
    },
  };
}
