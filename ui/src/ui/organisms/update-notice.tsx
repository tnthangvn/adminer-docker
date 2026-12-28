import { useTranslation } from "react-i18next";
import { useAppVersion } from "@/client/hooks/use-app-version";
import { useUnsavedChanges } from "@/client/hooks/use-unsaved-changes";
import { reloadPage } from "@/client/reload-page";
import { Button } from "@/ui/primitives/button";
import { cn } from "@/ui/utils";

export function UpdateNotice({ className }: { className?: string }) {
  const { t } = useTranslation();
  const { version, isOutdated } = useAppVersion();
  const { guard } = useUnsavedChanges();

  return (
    <div aria-live="polite">
      {isOutdated && (
        <div
          className={cn("flex flex-wrap items-center justify-between gap-x-4 gap-y-2 bg-raise px-4 py-2", className)}
        >
          <p className="min-w-0 flex-[1_1_220px]">{t("app.update.ready", { version })}</p>
          <Button onClick={() => guard(reloadPage)}>{t("app.update.reload")}</Button>
        </div>
      )}
    </div>
  );
}
