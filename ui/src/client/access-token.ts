import { readStored, writeStored } from "@/client/storage";

const STORAGE_KEY = "accessToken";

let captured: string | null = null;

export function captureAccessToken(): boolean {
  const token = new URLSearchParams(location.hash.slice(1)).get("token");
  if (!token) return false;
  captured = token;
  writeStored("sessionStorage", STORAGE_KEY, token);
  writeStored("localStorage", STORAGE_KEY, token);
  history.replaceState(history.state, "", location.pathname + location.search);
  return true;
}

export function readAccessToken(): string | null {
  return captured ?? readStored("sessionStorage", STORAGE_KEY) ?? readStored("localStorage", STORAGE_KEY);
}
