import { useParams } from "react-router";
import { SchemaRedirect } from "@/ui/organisms/schema-redirect";

export function DatabasePage() {
  const { connectionId = "", database = "" } = useParams();
  return <SchemaRedirect key={`${connectionId}/${database}`} connectionId={connectionId} database={database} />;
}
