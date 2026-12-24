import { readStored, writeStored } from "@/client/storage";

const STORAGE_KEY = "lastLogin";

export type LastLogin = { server: string; username: string };

export function rememberLogin({ server, username }: LastLogin) {
  writeStored("sessionStorage", STORAGE_KEY, JSON.stringify({ server, username }));
}

export function recallLogin(): LastLogin | undefined {
  try {
    const { server, username } = JSON.parse(readStored("sessionStorage", STORAGE_KEY) ?? "{}");
    return typeof server === "string" && typeof username === "string" ? { server, username } : undefined;
  } catch {
    return undefined;
  }
}
