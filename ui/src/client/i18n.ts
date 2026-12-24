import i18next from "i18next";
import { initReactI18next } from "react-i18next";
import enApp from "../../messages/en/app.json";
import enErrors from "../../messages/en/errors.json";
import viApp from "../../messages/vi/app.json";
import viErrors from "../../messages/vi/errors.json";

const STORAGE_KEY = "locale";

export const LOCALES = ["en", "vi"] as const;
export type Locale = (typeof LOCALES)[number];

export const resources = {
  en: { translation: { app: enApp, errors: enErrors } },
  vi: { translation: { app: viApp, errors: viErrors } },
};

declare module "i18next" {
  interface CustomTypeOptions {
    resources: (typeof resources)["en"];
  }
}

function toLocale(tag: string | null): Locale | undefined {
  const language = tag?.split("-")[0]?.toLowerCase();
  return LOCALES.find((locale) => locale === language);
}

function readSavedLocale() {
  try {
    return toLocale(localStorage.getItem(STORAGE_KEY));
  } catch {
    return undefined;
  }
}

function saveLocale(locale: Locale) {
  try {
    localStorage.setItem(STORAGE_KEY, locale);
  } catch {
    return;
  }
}

export function detectLocale(): Locale {
  return readSavedLocale() ?? navigator.languages.map(toLocale).find((locale) => locale !== undefined) ?? "en";
}

export async function changeLocale(locale: Locale) {
  saveLocale(locale);
  await i18next.changeLanguage(locale);
}

i18next.on("languageChanged", (locale) => {
  document.documentElement.lang = locale;
});

void i18next.use(initReactI18next).init({
  resources,
  lng: detectLocale(),
  fallbackLng: "en",
  supportedLngs: LOCALES,
  interpolation: { escapeValue: false },
});
