import { useParams } from "react-router";
import { SchemaExport } from "@/ui/organisms/export-form/schema-export";

export function ExportPage() {
  const { connectionId = "", database = "", schema = "" } = useParams();
  return <SchemaExport key={`${connectionId}/${database}/${schema}`} address={{ connectionId, database, schema }} />;
}
