import { useTranslation } from "react-i18next";
import type { HostKey } from "@/client/api/generated/model";
import { AlertDialog, AlertDialogCancel } from "@/ui/primitives/alert-dialog";
import { Button } from "@/ui/primitives/button";

type HostKeyDialogProps = { hostKey: HostKey; onTrust: () => void; onCancel: () => void };

export function HostKeyDialog({ hostKey, onTrust, onCancel }: HostKeyDialogProps) {
  const { t } = useTranslation();

  return (
    <AlertDialog title={t("connect.trust.title")} description={t("connect.trust.text")} onCancel={onCancel}>
      <dl className="flex flex-col gap-2 rounded-md border border-edge bg-ink px-3 py-2.5">
        <div>
          <dt className="text-xs text-muted">{t("connect.trust.host")}</dt>
          <dd className="font-mono wrap-anywhere">
            {hostKey.host}:{hostKey.port}
          </dd>
        </div>
        <div>
          <dt className="text-xs text-muted">
            {t("connect.trust.fingerprint")} ({hostKey.algorithm})
          </dt>
          <dd className="font-mono wrap-anywhere">{hostKey.fingerprint}</dd>
        </div>
      </dl>
      <div className="flex flex-wrap gap-2.5">
        <Button variant="primary" onClick={onTrust}>
          {t("connect.trust.yes")}
        </Button>
        <AlertDialogCancel asChild>
          <Button>{t("connect.trust.no")}</Button>
        </AlertDialogCancel>
      </div>
    </AlertDialog>
  );
}
