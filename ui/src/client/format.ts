import type { Locale } from "@/client/i18n";

const LARGE_UNITS = ["MB", "GB", "TB", "PB"];

const formatters = new Map<string, Intl.NumberFormat>();

export function formatNumber(value: number, locale: Locale, fractionDigits = 0): string {
  const key = `${locale}:${fractionDigits}`;
  let formatter = formatters.get(key);
  if (!formatter) {
    formatter = new Intl.NumberFormat(locale, {
      minimumFractionDigits: fractionDigits,
      maximumFractionDigits: fractionDigits,
    });
    formatters.set(key, formatter);
  }
  return formatter.format(value);
}

export function formatBytes(bytes: number, locale: Locale): string {
  if (bytes < 1024) return `${formatNumber(bytes, locale)} B`;
  const kilobytes = Math.round(bytes / 1024);
  if (kilobytes < 1024) return `${formatNumber(kilobytes, locale)} kB`;

  let size = bytes / 1024 ** 2;
  let unit = 0;
  while (Math.round(size * 10) / 10 >= 1024 && unit < LARGE_UNITS.length - 1) {
    size /= 1024;
    unit += 1;
  }
  return `${formatNumber(size, locale, 1)} ${LARGE_UNITS[unit]}`;
}
