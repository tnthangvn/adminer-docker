import { useTranslation } from "react-i18next";
import type { ExportScope } from "@/client/api/generated/model";
import { formatNumber } from "@/client/format";
import { useErrorText } from "@/client/hooks/use-error-text";
import { useLeftOut } from "@/client/hooks/use-left-out";
import { useLocale } from "@/client/hooks/use-locale";

type DumpNotesProps = { connectionId: string; database: string; scope: ExportScope };

export function DumpNotes({ connectionId, database, scope }: DumpNotesProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const errorText = useErrorText();
  const { data, error, isPlaceholderData, isLoading } = useLeftOut(connectionId, database, scope);
  const isChecking = isLoading || isPlaceholderData;
  const { objects = [], largeObjects = 0 } = data ?? {};
  const count = { count: largeObjects, value: formatNumber(largeObjects, locale) };

  return (
    <section
      aria-label={t("transfer.export.dump.missing")}
      aria-busy={isChecking}
      className="flex flex-col gap-2 rounded-[7px] border border-edge bg-panel px-3 py-2.5 text-xs"
    >
      <h2 className="text-[13px] font-semibold">{t("transfer.export.dump.missing")}</h2>
      <p>{t("transfer.export.dump.always")}</p>
      {largeObjects > 0 && <p>{t("transfer.export.dump.largeObjects", count)}</p>}
      {objects.length > 0 && (
        <>
          <p>{t("transfer.export.dump.objects")}</p>
          <ul
            tabIndex={0}
            aria-label={t("transfer.export.dump.objects")}
            className="flex max-h-48 flex-col gap-0.5 overflow-y-auto font-mono"
          >
            {objects.map((object) => (
              <li key={object} className="wrap-anywhere">
                {object}
              </li>
            ))}
          </ul>
        </>
      )}
      <p role="status" className="text-muted empty:hidden">
        {isChecking && t("transfer.export.dump.checking")}
        {!isChecking && data && !largeObjects && !objects.length && t("transfer.export.dump.nothingElse")}
      </p>
      {error && (
        <p role="alert" className="text-bin">
          {t("transfer.export.dump.notChecked", { reason: errorText(error) })}
        </p>
      )}
    </section>
  );
}
