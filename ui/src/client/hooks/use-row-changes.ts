import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  deleteRows,
  getGetRowQueryOptions,
  getListTablesQueryKey,
  getRow,
  insertRow,
  searchRows,
  updateRows,
} from "@/client/api/generated/browse/browse";
import type {
  Affected,
  InsertedRow,
  NewRow,
  RowKey,
  RowSearch,
  RowSelection,
  RowUpdate,
} from "@/client/api/generated/model";
import { queriesUnder } from "@/client/api/query-url";
import type { ApiError } from "@/client/api/request";
import type { TableAddress } from "@/client/paths";

const WHOLE_TEXT = 2 ** 31 - 2;
const BINARY_LIMIT = 4096;

export const shownRow = (key: RowKey): RowSelection => ({ key, binaryLimit: BINARY_LIMIT });

export function useRowChanges({ connectionId, database, schema, table }: TableAddress) {
  const queryClient = useQueryClient();
  const [tables] = getListTablesQueryKey(connectionId, database, schema);
  const refresh = () => {
    void queryClient.invalidateQueries({ queryKey: [tables] });
    return queryClient.invalidateQueries(queriesUnder(`${tables}/${table}/rows/`));
  };

  return {
    refresh,
    insert: useMutation<InsertedRow, ApiError, NewRow>({
      mutationFn: (row) => insertRow(connectionId, database, schema, table, row),
      onSuccess: refresh,
    }),
    update: useMutation<Affected, ApiError, RowUpdate>({
      mutationFn: (update) => updateRows(connectionId, database, schema, table, update),
      onSuccess: refresh,
    }),
    remove: useMutation<Affected, ApiError, RowKey[]>({
      mutationFn: (keys) => deleteRows(connectionId, database, schema, table, { keys }),
      onSuccess: refresh,
    }),
    readRow: async (key: RowKey) =>
      (await queryClient.fetchQuery(getGetRowQueryOptions(connectionId, database, schema, table, shownRow(key)))).cells,
    readWholeRow: async (key: RowKey) => (await getRow(connectionId, database, schema, table, { key })).cells,
    readWholePage: (search: RowSearch) =>
      searchRows(connectionId, database, schema, table, { ...search, textLimit: WHOLE_TEXT }),
  };
}
