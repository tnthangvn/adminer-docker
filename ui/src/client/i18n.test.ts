import { afterEach, expect, test, vi } from "vitest";
import { ErrorCode } from "@/client/api/generated/model";
import { changeLocale, detectLocale, LOCALES, resources } from "@/client/i18n";

function keysOf(value: object, prefix = ""): string[] {
  return Object.entries(value).flatMap(([key, child]) =>
    typeof child === "object" ? keysOf(child, `${prefix}${key}.`) : `${prefix}${key}`,
  );
}

function emptyKeysOf(value: object, prefix = ""): string[] {
  return Object.entries(value).flatMap(([key, child]) =>
    typeof child === "object" ? emptyKeysOf(child, `${prefix}${key}.`) : child.trim() ? [] : `${prefix}${key}`,
  );
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
});

test("en and vi have the same keys", () => {
  expect(keysOf(resources.vi.translation).sort()).toEqual(keysOf(resources.en.translation).sort());
});

test.each(LOCALES)("%s has no empty message", (locale) => {
  expect(emptyKeysOf(resources[locale].translation)).toEqual([]);
});

test.each(LOCALES)("%s translates every error code the API can return", (locale) => {
  const translated = keysOf(resources[locale].translation.errors);
  expect(Object.values(ErrorCode).filter((code) => !translated.includes(code))).toEqual([]);
});

test("starts in the first browser language the app supports", () => {
  vi.spyOn(navigator, "languages", "get").mockReturnValue(["fr-FR", "vi-VN", "en-US"]);
  expect(detectLocale()).toBe("vi");
});

test("falls back to English when no browser language is supported", () => {
  vi.spyOn(navigator, "languages", "get").mockReturnValue(["fr-FR"]);
  expect(detectLocale()).toBe("en");
});

test("remembers the chosen language over the browser language", async () => {
  vi.spyOn(navigator, "languages", "get").mockReturnValue(["en-US"]);
  await changeLocale("vi");
  expect(detectLocale()).toBe("vi");
  expect(document.documentElement.lang).toBe("vi");
});
