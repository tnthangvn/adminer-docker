import type { Locale } from "@/client/i18n";

const UNITS = [
  ["day", 86_400_000],
  ["hour", 3_600_000],
  ["minute", 60_000],
  ["second", 1000],
] as const;

export function formatDuration(milliseconds: number, locale: Locale): string {
  if (milliseconds < 1000) return `< ${amount(1, "second", locale)}`;
  const largest = UNITS.findIndex(([, size]) => milliseconds >= size);
  let rest = milliseconds;
  return UNITS.slice(largest, largest + 2)
    .flatMap(([unit, size]) => {
      const count = Math.floor(rest / size);
      rest %= size;
      return count > 0 ? amount(count, unit, locale) : [];
    })
    .join(" ");
}

const amount = (count: number, unit: string, locale: Locale) =>
  new Intl.NumberFormat(locale, { style: "unit", unit, unitDisplay: "short" }).format(count);
