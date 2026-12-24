import type { TableAddress } from "@/client/paths";

export const NO_SCHEMA = "-";

export function referencedTable(
  { connectionId, database, schema }: TableAddress,
  reference: { schema: string; table: string },
): TableAddress {
  const isOtherDatabase = schema === NO_SCHEMA && reference.schema !== NO_SCHEMA;
  return isOtherDatabase
    ? { connectionId, database: reference.schema, schema: NO_SCHEMA, table: reference.table }
    : { connectionId, database, schema: reference.schema, table: reference.table };
}
