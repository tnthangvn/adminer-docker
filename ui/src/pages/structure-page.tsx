import { useParams } from "react-router";
import { TableStructure } from "@/ui/organisms/structure/table-structure";
import { TableSidebar } from "@/ui/organisms/table-data/table-sidebar";

export function StructurePage() {
  const { connectionId = "", database = "", schema = "", table = "" } = useParams();
  const address = { connectionId, database, schema, table };

  return (
    <div className="flex min-h-0 flex-1">
      <TableSidebar key={`${connectionId}/${database}/${schema}`} {...address} />
      <TableStructure key={`${connectionId}/${database}/${schema}/${table}`} address={address} />
    </div>
  );
}
