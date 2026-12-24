import { type Connection, type Profile, System } from "@/client/api/generated/model";
import { servesKeys } from "@/client/api/redis";
import { databasePath, databasesPath, redisKeysPath } from "@/client/paths";

const SQLITE_DATABASE = "main";

export const SYSTEMS = {
  postgresql: { name: "PostgreSQL", server: "localhost:5432" },
  mysql: { name: "MySQL", server: "localhost:3306" },
  sqlite: { name: "SQLite", server: "" },
  redis: { name: "Redis", server: "localhost:6379" },
};

export function addressOf({ system, ssh, server }: Profile): string {
  const { name, server: defaultServer } = SYSTEMS[system];
  return `${name}, ${ssh ? `SSH ${ssh.host}` : server || defaultServer}`;
}

export function startPath(connection: Connection): string {
  const { id, database, system } = connection;
  if (servesKeys(connection)) return redisKeysPath(id, database ?? 0);
  if (system === System.sqlite) return databasePath(id, SQLITE_DATABASE);
  return database ? databasePath(id, database) : databasesPath(id);
}

export const fileNameOf = (path: string): string => path.split(/[\\/]/).at(-1) || path;
