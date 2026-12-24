import { keepPreviousData } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { useCountRows, useSearchRows } from "@/client/api/generated/browse/browse";
import type { RowSearch } from "@/client/api/generated/model";
import type { TableAddress } from "@/client/paths";
import { requestFilters, type TableView } from "@/client/table-data/table-view";

const TEXT_LIMIT = 200;

export function useTableRows({ connectionId, database, schema, table }: TableAddress, view: TableView) {
  const search = useMemo<RowSearch>(
    () => ({
      filters: requestFilters(view.filters),
      sorts: view.sorts,
      columns: null,
      limit: view.limit,
      offset: (view.page - 1) * view.limit,
      textLimit: TEXT_LIMIT,
    }),
    [view],
  );
  const page = useSearchRows(connectionId, database, schema, table, search, {
    query: { placeholderData: keepPreviousData, refetchOnWindowFocus: false },
  });
  const [offset, setOffset] = useState(search.offset);
  if (page.data && !page.isPlaceholderData && offset !== search.offset) setOffset(search.offset);
  const count = useCountRows(
    connectionId,
    database,
    schema,
    table,
    { filters: search.filters },
    {
      query: { refetchOnWindowFocus: false },
    },
  );
  return { search, page, offset, count };
}
