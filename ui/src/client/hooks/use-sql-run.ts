import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { getListSchemasUrl } from "@/client/api/generated/browse/browse";
import type { QueryResults } from "@/client/api/generated/model";
import { cancelQuery, explainQuery, runQuery } from "@/client/api/generated/query/query";
import { queriesUnder } from "@/client/api/query-url";
import type { ApiError } from "@/client/api/request";
import type { SchemaAddress } from "@/client/paths";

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

export function useSqlRun({ connectionId, database, schema }: SchemaAddress) {
  const queryClient = useQueryClient();
  const running = useRef<{ queryId: string; controller: AbortController }>(null);
  useEffect(() => () => running.current?.controller.abort(), []);

  const refresh = () => void queryClient.invalidateQueries(queriesUnder(getListSchemasUrl(connectionId, database)));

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
          const { plan } = await explainQuery(connectionId, database, { schema, sql, analyze }, { signal });
          return { kind: "explain", plan };
        } catch (error) {
          throw signal.aborted ? cancelled() : error;
        }
      }
      const { sql, rowLimit, stopOnError, transaction } = request;
      const body = { queryId, schema, sql, rowLimit, stopOnError, transaction };
      return { kind: "run", request, ...(await runQuery(connectionId, database, body, { signal })) };
    },
    onSuccess: (answer) => {
      if (answer.kind === "run" && answer.results.some(({ columns }) => !columns)) refresh();
    },
    onError: (_, { kind }) => {
      if (kind === "run") refresh();
    },
  });
  const cancel = useMutation<void, ApiError, string>({
    mutationFn: (queryId) => cancelQuery(connectionId, database, queryId),
  });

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
