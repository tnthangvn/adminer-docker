import { useParams } from "react-router";
import { TableList } from "@/ui/organisms/table-list";

export function TablesPage() {
  const { connectionId = "", database = "", schema = "" } = useParams();
  return <TableList key={`${database}/${schema}`} connectionId={connectionId} database={database} schema={schema} />;
}
