import { useEffect } from "react";
import { type Connection, System } from "@/client/api/generated/model";
import { servesKeys } from "@/client/api/redis";
import { rememberDatabase } from "@/client/recent-databases";

export function useRememberDatabase(connection?: Connection, database?: string) {
  useEffect(() => {
    if (!connection || database === undefined) return;
    if (servesKeys(connection) || connection.system === System.sqlite) return;
    rememberDatabase(connection, database);
  }, [connection, database]);
}
