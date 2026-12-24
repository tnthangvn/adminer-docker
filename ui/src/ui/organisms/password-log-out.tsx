import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { hasPasswordToken } from "@/client/access-token";
import { endPasswordSession } from "@/client/password-log-in";
import { Button } from "@/ui/primitives/button";

export function PasswordLogOut() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [state, setState] = useState<"idle" | "sending" | "failed">("idle");

  if (!hasPasswordToken()) return null;

  const logOut = async () => {
    setState("sending");
    if (await endPasswordSession()) queryClient.clear();
    else setState("failed");
  };

  return (
    <>
      <Button variant="link" className="text-muted" disabled={state === "sending"} onClick={logOut}>
        {t("app.logOut")}
      </Button>
      {state === "failed" && (
        <p role="alert" className="text-xs text-bin">
          {t("app.logOutFailed")}
        </p>
      )}
    </>
  );
}
