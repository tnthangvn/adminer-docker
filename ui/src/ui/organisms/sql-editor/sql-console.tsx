import { useGetConnection } from "@/client/api/generated/connection/connection";
import { useSuggestedTables } from "@/client/hooks/use-suggested-tables";
import type { SchemaAddress } from "@/client/paths";
import { SqlRunner } from "@/ui/organisms/sql-editor/sql-runner";

export function SqlConsole({ address }: { address: SchemaAddress }) {
  const { connectionId, database, schema } = address;
  const { data: connection } = useGetConnection(connectionId);
  const tables = useSuggestedTables(address);
  if (!connection) return null;

  return (
    <SqlRunner
      connection={connection}
      target={address}
      scope={[connection.via, connection.server, database].filter(Boolean).join("/")}
      place={connection.capabilities?.schemas === false ? database : schema}
      tables={tables}
    />
  );
}
