import { useParams } from "react-router";
import { DatabaseList } from "@/ui/organisms/database-list";

export function DatabasesPage() {
  const { connectionId = "" } = useParams();
  return <DatabaseList key={connectionId} connectionId={connectionId} />;
}
