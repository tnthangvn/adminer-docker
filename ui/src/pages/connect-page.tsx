import { useTranslation } from "react-i18next";
import { useLocation } from "react-router";
import type { ConnectState } from "@/client/providers/app-providers";
import { AppVersion } from "@/ui/organisms/app-version";
import { ConnectScreen } from "@/ui/organisms/connect-screen";
import { PasswordLogOut } from "@/ui/organisms/password-log-out";
import { Preferences } from "@/ui/organisms/preferences";
import { UpdateNotice } from "@/ui/organisms/update-notice";
import { ConnectTemplate } from "@/ui/templates/connect-template";

export function ConnectPage() {
  const { t } = useTranslation();
  const state = useLocation().state as ConnectState;

  return (
    <ConnectTemplate
      title={t("connect.title")}
      note={t("connect.footer")}
      preferences={
        <>
          <AppVersion />
          <Preferences />
          <PasswordLogOut />
        </>
      }
    >
      <UpdateNotice className="mb-4 rounded-lg border border-edge" />
      <ConnectScreen connectionEnded={Boolean(state?.connectionEnded)} />
    </ConnectTemplate>
  );
}
