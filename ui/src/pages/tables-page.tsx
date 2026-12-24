import { useParams } from "react-router";
import { TableList } from "@/ui/organisms/table-list";

export function TablesPage() {
  const { connectionId = "", database = "", schema = "" } = useParams();
  const address = { connectionId, database, schema };
  return <TableList key={`${connectionId}/${database}/${schema}`} {...address} />;
}
