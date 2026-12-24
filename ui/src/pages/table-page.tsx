import { useParams } from "react-router";
import { TableData } from "@/ui/organisms/table-data/table-data";
import { TableSidebar } from "@/ui/organisms/table-data/table-sidebar";

export function TablePage() {
  const { connectionId = "", database = "", schema = "", table = "" } = useParams();
  const address = { connectionId, database, schema, table };

  return (
    <div className="flex min-h-0 flex-1">
      <TableSidebar key={`${connectionId}/${database}/${schema}`} {...address} />
      <TableData key={`${connectionId}/${database}/${schema}/${table}`} address={address} />
    </div>
  );
}
