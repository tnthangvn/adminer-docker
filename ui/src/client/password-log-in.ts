import { hasPasswordToken, storePasswordToken } from "@/client/access-token";
import { logInWithPassword, logOutOfPassword } from "@/client/api/generated/setting/setting";
import type { ApiError } from "@/client/api/request";
import { requirePassword } from "@/client/password-session";

const DEFAULT_WAIT_SECONDS = 60;

export type PasswordResult =
  { status: "ok" | "wrong" | "forbidden" | "failed" | "unreachable" } | { status: "wait"; seconds: number };

export async function startPasswordSession(password: string): Promise<PasswordResult> {
  try {
    const { token } = await logInWithPassword({ password });
    storePasswordToken(token);
    return { status: "ok" };
  } catch (failure) {
    const { status, retryAfter } = failure as ApiError;
    if (status === undefined) return { status: "unreachable" };
    if (status === 401) return { status: "wrong" };
    if (status === 403) return { status: "forbidden" };
    if (status === 429) return { status: "wait", seconds: retryAfter || DEFAULT_WAIT_SECONDS };
    return { status: "failed" };
  }
}

export async function endPasswordSession(): Promise<boolean> {
  if (!hasPasswordToken()) return true;
  try {
    await logOutOfPassword();
  } catch {
    return false;
  }
  requirePassword();
  return true;
}
