import { useMemo } from "react";
import { useListTables } from "@/client/api/generated/browse/browse";
import { useGetSchemaGraph } from "@/client/api/generated/schema/schema";
import type { SqlPlace } from "@/client/hooks/use-sql-run";

export function useSuggestedTables({ connectionId, database = "", schema = "" }: SqlPlace) {
  const query = { enabled: database !== "" && schema !== "" };
  const { data: tables } = useListTables(connectionId, database, schema, { query });
  const { data: graph } = useGetSchemaGraph(connectionId, database, schema, { query });
  return useMemo(() => {
    const columns = new Map(graph?.tables.map((table) => [table.name, table.columns.map(({ name }) => name)]));
    return (tables ?? []).map(({ name }) => ({ name, columns: columns.get(name) ?? [] }));
  }, [tables, graph]);
}
