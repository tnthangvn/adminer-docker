import { readStored, removeStored, writeStored } from "@/client/storage";

const STORAGE_KEY = "accessToken";
const PASSWORD_STORAGE_KEY = "passwordSession";

let captured: string | null = null;
let capturedPassword: string | null = null;

export function storeAccessToken(token: string) {
  forgetPasswordToken();
  captured = token;
  writeStored("sessionStorage", STORAGE_KEY, token);
  writeStored("localStorage", STORAGE_KEY, token);
}

export function storePasswordToken(token: string) {
  capturedPassword = token;
  writeStored("sessionStorage", PASSWORD_STORAGE_KEY, token);
}

export function forgetPasswordToken() {
  capturedPassword = null;
  removeStored("sessionStorage", PASSWORD_STORAGE_KEY);
}

const readPasswordToken = () => capturedPassword ?? readStored("sessionStorage", PASSWORD_STORAGE_KEY);

export const hasPasswordToken = () => readPasswordToken() !== null;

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
  return (
    readPasswordToken() ??
    captured ??
    readStored("sessionStorage", STORAGE_KEY) ??
    readStored("localStorage", STORAGE_KEY)
  );
}
