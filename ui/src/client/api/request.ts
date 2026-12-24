import type { ErrorBody } from "@/client/api/generated/model";
import { readAccessToken } from "@/client/access-token";

export type ErrorType<Body> = Error & { info?: Body; status?: number };
export type ApiError = ErrorType<ErrorBody>;

function parseJson(text: string) {
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}

export async function request<T>(url: string, options: RequestInit): Promise<T> {
  const headers = new Headers(options.headers);
  const token = readAccessToken();
  if (token) headers.set("Authorization", `Bearer ${token}`);

  const response = await fetch(url, { ...options, headers });
  const body = parseJson(await response.text());
  if (!response.ok) throw Object.assign(new Error(), { status: response.status, info: body });
  return body;
}
