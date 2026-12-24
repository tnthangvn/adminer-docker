import { System } from "@/client/api/redis";
import { readStored, writeStored } from "@/client/storage";

const STORAGE_KEY = "lastLogin";

export type LastLogin = { system?: System; server: string; username: string; profileId?: string };

export function rememberLogin({ system, server, username, profileId }: LastLogin) {
  writeStored("sessionStorage", STORAGE_KEY, JSON.stringify({ system, server, username, profileId }));
}

export function recallLogin(): LastLogin | undefined {
  try {
    const { system, server, username, profileId } = JSON.parse(readStored("sessionStorage", STORAGE_KEY) ?? "{}");
    if (typeof server !== "string" || typeof username !== "string") return undefined;
    return { system: Object.values(System).find((name) => name === system), server, username, profileId };
  } catch {
    return undefined;
  }
}
