import { readStored, writeStored } from "@/client/storage";

const STORAGE_KEY = "lastLogin";

export type LastLogin = { server: string; username: string; profileId?: string };

export function rememberLogin({ server, username, profileId }: LastLogin) {
  writeStored("sessionStorage", STORAGE_KEY, JSON.stringify({ server, username, profileId }));
}

export function recallLogin(): LastLogin | undefined {
  try {
    const { server, username, profileId } = JSON.parse(readStored("sessionStorage", STORAGE_KEY) ?? "{}");
    return typeof server === "string" && typeof username === "string" ? { server, username, profileId } : undefined;
  } catch {
    return undefined;
  }
}
