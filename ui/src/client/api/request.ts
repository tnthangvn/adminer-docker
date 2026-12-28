import type { ErrorBody } from "@/client/api/redis";
import { readAccessToken } from "@/client/access-token";
import { noteRejectedToken } from "@/client/password-session";

export type ErrorType<Body> = Error & { info?: Body; status?: number; retryAfter?: number };
export type ApiError = ErrorType<ErrorBody>;

export function parseJson(text: string) {
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}

const BACKGROUND_CHECK_URL = "/api/health";

export function failureOf(status: number, text: string, token: string | null, canSignOut = true): ApiError {
  const info = parseJson(text);
  if (canSignOut && status === 401 && info?.error?.code === "AUTH.PASSWORD_REQUIRED") noteRejectedToken(token);
  return Object.assign(new Error(), { status, info });
}

export async function send(url: string, options: RequestInit): Promise<Response> {
  const headers = new Headers(options.headers);
  const token = readAccessToken();
  if (token) headers.set("Authorization", `Bearer ${token}`);

  const response = await fetch(url, { ...options, headers });
  if (!response.ok) {
    const failure = failureOf(response.status, await response.text(), token, url !== BACKGROUND_CHECK_URL);
    throw Object.assign(failure, { retryAfter: Number(response.headers.get("Retry-After")) });
  }
  return response;
}

export async function request<T>(url: string, options: RequestInit): Promise<T> {
  const response = await send(url, options);
  return parseJson(await response.text());
}
