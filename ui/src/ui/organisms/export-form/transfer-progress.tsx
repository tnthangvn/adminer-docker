import { useTranslation } from "react-i18next";
import { formatBytes } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { Button } from "@/ui/primitives/button";

type TransferProgressProps = {
  label: string;
  bytes: number;
  totalBytes?: number;
  cancelling: boolean;
  onCancel: () => void;
};

export function TransferProgress({ label, bytes, totalBytes, cancelling, onCancel }: TransferProgressProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const isSent = totalBytes !== undefined && bytes >= totalBytes;
  const percent = totalBytes && !isSent ? Math.floor((bytes / totalBytes) * 100) : undefined;
  const size = formatBytes(bytes, locale);
  const detail = isSent
    ? t("transfer.processing")
    : totalBytes
      ? t("transfer.transferredOf", { size, total: formatBytes(totalBytes, locale) })
      : t("transfer.transferred", { size });

  return (
    <div className="flex flex-col gap-2">
      <p className="wrap-anywhere">{label}</p>
      <div
        role="progressbar"
        aria-label={label}
        aria-valuenow={percent}
        aria-valuetext={detail}
        className="h-1.5 overflow-hidden rounded-[3px] bg-edge"
      >
        {percent === undefined ? (
          <div className="h-full w-2/5 bg-amber motion-safe:animate-slide motion-reduce:w-full" />
        ) : (
          <div className="h-full bg-amber" style={{ width: `${percent}%` }} />
        )}
      </div>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-xs text-muted">{detail}</p>
        <Button disabled={cancelling} onClick={onCancel}>
          {t(cancelling ? "transfer.cancelling" : "transfer.cancel")}
        </Button>
      </div>
    </div>
  );
}
