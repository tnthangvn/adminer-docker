import { useParams } from "react-router";
import { ServerSqlConsole } from "@/ui/organisms/sql-editor/server-sql-console";

export function ServerSqlPage() {
  const { connectionId = "" } = useParams();
  return <ServerSqlConsole key={connectionId} connectionId={connectionId} />;
}
