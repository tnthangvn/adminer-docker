export const DEFAULT_ROW_LIMIT = 1000;
export const MAX_ROW_LIMIT = 10_000;

export function readRowLimit(text: string): number | null {
  if (text === "") return DEFAULT_ROW_LIMIT;
  const limit = Number(text);
  return Number.isInteger(limit) && limit >= 1 && limit <= MAX_ROW_LIMIT ? limit : null;
}
