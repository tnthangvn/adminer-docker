import { readStored, writeStored } from "@/client/storage";

const STORAGE_KEY = "accessToken";

let captured: string | null = null;

export function storeAccessToken(token: string) {
  captured = token;
  writeStored("sessionStorage", STORAGE_KEY, token);
  writeStored("localStorage", STORAGE_KEY, token);
}

export function takeFromAddress(name: "token" | "code"): string | null {
  const value = new URLSearchParams(location.hash.slice(1)).get(name);
  if (value) history.replaceState(history.state, "", location.pathname + location.search);
  return value;
}

export function captureAccessToken(): boolean {
  const token = takeFromAddress("token");
  if (token) storeAccessToken(token);
  return token !== null;
}

export function readAccessToken(): string | null {
  return captured ?? readStored("sessionStorage", STORAGE_KEY) ?? readStored("localStorage", STORAGE_KEY);
}
