import { useParams } from "react-router";
import { SqlConsole } from "@/ui/organisms/sql-editor/sql-console";

export function SqlPage() {
  const { connectionId = "", database = "", schema = "" } = useParams();
  return <SqlConsole key={`${connectionId}/${database}/${schema}`} address={{ connectionId, database, schema }} />;
}
