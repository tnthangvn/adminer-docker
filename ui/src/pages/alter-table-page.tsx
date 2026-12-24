import { useParams } from "react-router";
import { AlterTable } from "@/ui/organisms/alter/alter-table";

export function AlterTablePage() {
  const { connectionId = "", database = "", schema = "", table = "" } = useParams();
  const address = { connectionId, database, schema, table };
  return <AlterTable key={`${connectionId}/${database}/${schema}/${table}`} address={address} />;
}
