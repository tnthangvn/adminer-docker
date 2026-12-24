import i18next from "i18next";
import { initReactI18next } from "react-i18next";
import { readStored, writeStored } from "@/client/storage";
import enAlter from "../../messages/en/alter.json";
import enApp from "../../messages/en/app.json";
import enBrowse from "../../messages/en/browse.json";
import enConnect from "../../messages/en/connect.json";
import enData from "../../messages/en/data.json";
import enErrors from "../../messages/en/errors.json";
import enQuery from "../../messages/en/query.json";
import enRedis from "../../messages/en/redis.json";
import enSchema from "../../messages/en/schema.json";
import enStructure from "../../messages/en/structure.json";
import enTransfer from "../../messages/en/transfer.json";
import viAlter from "../../messages/vi/alter.json";
import viApp from "../../messages/vi/app.json";
import viBrowse from "../../messages/vi/browse.json";
import viConnect from "../../messages/vi/connect.json";
import viData from "../../messages/vi/data.json";
import viErrors from "../../messages/vi/errors.json";
import viQuery from "../../messages/vi/query.json";
import viRedis from "../../messages/vi/redis.json";
import viSchema from "../../messages/vi/schema.json";
import viStructure from "../../messages/vi/structure.json";
import viTransfer from "../../messages/vi/transfer.json";

const STORAGE_KEY = "locale";

export const LOCALES = ["en", "vi"] as const;
export type Locale = (typeof LOCALES)[number];

export const resources = {
  en: {
    translation: {
      alter: enAlter,
      app: enApp,
      browse: enBrowse,
      connect: enConnect,
      data: enData,
      errors: enErrors,
      query: enQuery,
      redis: enRedis,
      schema: enSchema,
      structure: enStructure,
      transfer: enTransfer,
    },
  },
  vi: {
    translation: {
      alter: viAlter,
      app: viApp,
      browse: viBrowse,
      connect: viConnect,
      data: viData,
      errors: viErrors,
      query: viQuery,
      redis: viRedis,
      schema: viSchema,
      structure: viStructure,
      transfer: viTransfer,
    },
  },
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

export function detectLocale(): Locale {
  return (
    toLocale(readStored("localStorage", STORAGE_KEY)) ??
    navigator.languages.map(toLocale).find((locale) => locale !== undefined) ??
    "en"
  );
}

export async function changeLocale(locale: Locale) {
  writeStored("localStorage", STORAGE_KEY, locale);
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
