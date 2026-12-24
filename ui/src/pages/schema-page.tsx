import { useParams } from "react-router";
import { SchemaDiagram } from "@/ui/organisms/schema-diagram";

export function SchemaPage() {
  const { connectionId = "", database = "", schema = "" } = useParams();
  const address = { connectionId, database, schema };
  return <SchemaDiagram key={`${connectionId}/${database}/${schema}`} {...address} />;
}
