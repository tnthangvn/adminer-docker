import { forgetPasswordToken, readAccessToken } from "@/client/access-token";

let isRequired = false;
const listeners = new Set<() => void>();

function setRequired(next: boolean) {
  isRequired = next;
  listeners.forEach((listener) => listener());
}

export const isPasswordRequired = () => isRequired;

export function onPasswordRequiredChange(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

export function requirePassword() {
  forgetPasswordToken();
  setRequired(true);
}

export function noteRejectedToken(token: string | null) {
  if (token === readAccessToken()) requirePassword();
}

export const reopenApp = () => setRequired(false);
