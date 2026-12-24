import { countRows } from "@/client/api/generated/browse/browse";
import type { ApiError } from "@/client/api/request";
import type { TableAddress } from "@/client/paths";
import { requestFilters, type RowFilter } from "@/client/table-data/table-view";

const LONGEST_CHECK_MS = 1000;

export type CheckFilter = (filter: RowFilter) => Promise<ApiError | undefined>;

export function useFilterCheck({ connectionId, database, schema, table }: TableAddress): CheckFilter {
  return async (filter) => {
    const filters = requestFilters([filter]);
    const signal = AbortSignal.timeout(LONGEST_CHECK_MS);
    try {
      await countRows(connectionId, database, schema, table, { filters }, { signal });
    } catch (failure) {
      const error = failure as ApiError;
      if (error.status === 422) return error;
    }
    return undefined;
  };
}
