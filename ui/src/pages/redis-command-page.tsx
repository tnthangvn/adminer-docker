import { useParams } from "react-router";
import { CommandConsole } from "@/ui/organisms/redis/command-console";

export function RedisCommandPage() {
  const { connectionId = "", database = "" } = useParams();
  return <CommandConsole key={`${connectionId}/${database}`} address={{ connectionId, database: Number(database) }} />;
}
