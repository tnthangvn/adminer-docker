import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { usePasswordRequired } from "@/client/hooks/use-password-required";
import { PasswordForm } from "@/ui/organisms/password-form";
import { Preferences } from "@/ui/organisms/preferences";
import { PasswordTemplate } from "@/ui/templates/password-template";

export function PasswordGate({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  if (!usePasswordRequired()) return children;

  return (
    <PasswordTemplate title={t("app.name")} note={t("app.password.text")} preferences={<Preferences />}>
      <PasswordForm />
    </PasswordTemplate>
  );
}
