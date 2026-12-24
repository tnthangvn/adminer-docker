import { useParams } from "react-router";
import { SchemaImport } from "@/ui/organisms/import-form/schema-import";

export function ImportPage() {
  const { connectionId = "", database = "", schema = "" } = useParams();
  return <SchemaImport key={`${connectionId}/${database}/${schema}`} address={{ connectionId, database, schema }} />;
}
