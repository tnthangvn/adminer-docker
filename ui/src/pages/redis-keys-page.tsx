import { useParams } from "react-router";
import { KeyBrowser } from "@/ui/organisms/redis/key-browser";

export function RedisKeysPage() {
  const { connectionId = "", database = "" } = useParams();
  return <KeyBrowser key={`${connectionId}/${database}`} address={{ connectionId, database: Number(database) }} />;
}
