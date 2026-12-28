import { useTranslation } from "react-i18next";
import { useAppVersion } from "@/client/hooks/use-app-version";
import { cn } from "@/ui/utils";

export function AppVersion({ isShort = false, className }: { isShort?: boolean; className?: string }) {
  const { t } = useTranslation();
  const { version } = useAppVersion();
  if (!version) return null;
  const full = t("app.version", { version });

  return (
    <span title={isShort ? full : undefined} className={cn("text-xs whitespace-nowrap text-muted", className)}>
      {isShort ? (
        <>
          <span aria-hidden className="font-mono">
            v{version}
          </span>
          <span className="sr-only">{full}</span>
        </>
      ) : (
        full
      )}
    </span>
  );
}
