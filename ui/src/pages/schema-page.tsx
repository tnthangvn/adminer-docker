import { useParams } from "react-router";
import { SchemaDiagram } from "@/ui/organisms/schema-diagram";

export function SchemaPage() {
  const { connectionId = "", database = "", schema = "" } = useParams();
  return (
    <SchemaDiagram key={`${database}/${schema}`} connectionId={connectionId} database={database} schema={schema} />
  );
}
