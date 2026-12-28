import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { getListSchemasUrl } from "@/client/api/generated/browse/browse";
import type { ImportedRows, ImportRowsParams, SqlImportReport } from "@/client/api/generated/model";
import { getImportRowsUrl, getImportSqlUrl } from "@/client/api/generated/transfer/transfer";
import { queriesUnder } from "@/client/api/query-url";
import type { ApiError } from "@/client/api/request";
import { upload } from "@/client/api/upload";
import type { SchemaAddress } from "@/client/paths";

export type ImportRequest =
  | { kind: "sql"; file: File; stopOnError: boolean; transaction: boolean; replace: boolean }
  | ({ kind: "rows"; file: File; table: string } & ImportRowsParams);
export type ImportResult = SqlImportReport | ImportedRows;

function urlOf({ connectionId, database, schema }: SchemaAddress, request: ImportRequest): string {
  if (request.kind === "sql") {
    const { stopOnError, transaction, replace } = request;
    return getImportSqlUrl(connectionId, database, { schema, stopOnError, transaction, replace });
  }
  const { table, format, header, mode } = request;
  return getImportRowsUrl(connectionId, database, schema, table, { format, header, mode });
}

export function useImport(address: SchemaAddress) {
  const queryClient = useQueryClient();
  const [sentBytes, setSentBytes] = useState(0);
  const [isCancelled, setIsCancelled] = useState(false);
  const running = useRef<AbortController>(null);
  useEffect(() => () => running.current?.abort(), []);

  const { mutate, reset, isPending, error, data, variables } = useMutation<ImportResult, ApiError, ImportRequest>({
    mutationFn: (request) => {
      running.current = new AbortController();
      setSentBytes(0);
      setIsCancelled(false);
      return upload(urlOf(address, request), request.file, {
        signal: running.current.signal,
        onProgress: setSentBytes,
      });
    },
    onSettled: () => {
      const schemas = getListSchemasUrl(address.connectionId, address.database);
      void queryClient.invalidateQueries(queriesUnder(schemas));
    },
  });

  return {
    isPending,
    sentBytes,
    isCancelled,
    error,
    result: data,
    request: variables,
    start: (request: ImportRequest) => mutate(request),
    cancel: () => {
      setIsCancelled(true);
      running.current?.abort();
    },
    reset,
  };
}
