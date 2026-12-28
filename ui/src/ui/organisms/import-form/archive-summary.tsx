import { useTranslation } from "react-i18next";
import type { ArchiveContents } from "@/client/api/generated/model";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";

function timeText(written: string, locale: string) {
  return new Date(written).toLocaleString(locale, { dateStyle: "medium", timeStyle: "short" });
}

export function ArchiveSummary({ contents }: { contents: ArchiveContents }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const { database, serverVersion, created, tables, schemas, largeObjects, complete } = contents;
  const facts = [
    [t("transfer.archive.database"), database],
    [t("transfer.archive.server"), serverVersion],
    [t("transfer.archive.created"), created && timeText(created, locale)],
    [t("transfer.archive.tables"), formatNumber(tables, locale)],
    [t("transfer.archive.schemas"), schemas.join(", ")],
    [t("transfer.archive.largeObjects"), largeObjects && t("transfer.archive.included")],
  ] as const;

  return (
    <section
      aria-label={t("transfer.archive.title")}
      className="flex flex-col gap-2 rounded-[7px] border border-edge bg-panel px-3 py-2.5"
    >
      <h2 className="font-semibold">{t("transfer.archive.title")}</h2>
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1">
        {facts.map(
          ([label, value]) =>
            value && (
              <div key={label} className="contents">
                <dt className="text-muted">{label}</dt>
                <dd className="max-h-24 overflow-auto font-mono wrap-anywhere">{value}</dd>
              </div>
            ),
        )}
      </dl>
      {!complete && <p className="text-xs text-muted">{t("transfer.archive.partial")}</p>}
    </section>
  );
}
