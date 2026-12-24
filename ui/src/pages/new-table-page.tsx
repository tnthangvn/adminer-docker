import { useParams } from "react-router";
import { NewTable } from "@/ui/organisms/alter/alter-table";

export function NewTablePage() {
  const { connectionId = "", database = "", schema = "" } = useParams();
  return <NewTable key={`${connectionId}/${database}/${schema}`} address={{ connectionId, database, schema }} />;
}
