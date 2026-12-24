export const EXPIRY_UNITS = { second: 1000, minute: 60_000, hour: 3_600_000, day: 86_400_000 } as const;
export type ExpiryUnit = keyof typeof EXPIRY_UNITS;
export type ExpiryDraft = { amount: string; unit: ExpiryUnit };
export type ExpiryProblem = "tooShort" | "tooLong";

export const EMPTY_EXPIRY: ExpiryDraft = { amount: "", unit: "second" };

export function readExpiry({ amount, unit }: ExpiryDraft): { ttlMs: number } | { problem: ExpiryProblem } {
  const ttlMs = Number(amount) * EXPIRY_UNITS[unit];
  if (ttlMs < 1) return { problem: "tooShort" };
  return Number.isSafeInteger(ttlMs) ? { ttlMs } : { problem: "tooLong" };
}
