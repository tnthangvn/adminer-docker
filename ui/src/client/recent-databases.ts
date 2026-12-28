import type { Connection } from "@/client/api/generated/model";
import { readStored, writeStored } from "@/client/storage";

const STORAGE_KEY = "recentDatabases";
const LIMIT = 5;

const placeOf = ({ profileId, system, server, username }: Connection) =>
  profileId ?? JSON.stringify([system, server, username]);

function readPlaces(): Record<string, unknown> {
  try {
    return { ...JSON.parse(readStored("localStorage", STORAGE_KEY) ?? "{}") };
  } catch {
    return {};
  }
}

export function recallDatabases(connection: Connection): string[] {
  const names = readPlaces()[placeOf(connection)];
  return Array.isArray(names) ? names.filter((name) => typeof name === "string").slice(0, LIMIT) : [];
}

export function rememberDatabase(connection: Connection, database: string) {
  const others = recallDatabases(connection).filter((name) => name !== database);
  const names = [database, ...others].slice(0, LIMIT);
  writeStored("localStorage", STORAGE_KEY, JSON.stringify({ ...readPlaces(), [placeOf(connection)]: names }));
}
