import { useQueryClient } from "@tanstack/react-query";
import { LoaderCircle } from "lucide-react";
import { useState, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { useLocale } from "@/client/hooks/use-locale";
import { startPasswordSession, type PasswordResult } from "@/client/password-log-in";
import { reopenApp } from "@/client/password-session";
import { Field } from "@/ui/molecules/field";
import { PasswordInput } from "@/ui/molecules/password-input";
import { Button } from "@/ui/primitives/button";

type Failure = PasswordResult | { status: "empty" };

export function PasswordForm() {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const queryClient = useQueryClient();
  const [password, setPassword] = useState("");
  const [isSending, setIsSending] = useState(false);
  const [failure, setFailure] = useState<Failure>();

  const textOf = (result: Failure) => {
    switch (result.status) {
      case "ok":
        return undefined;
      case "empty":
        return t("errors.AUTH.PASSWORD_REQUIRED");
      case "wrong":
        return t("errors.AUTH.PASSWORD_WRONG");
      case "forbidden":
        return t("errors.AUTH.FORBIDDEN_ORIGIN");
      case "failed":
        return t("errors.INTERNAL.UNEXPECTED");
      case "unreachable":
        return t("app.unreachable");
      case "wait": {
        const [value, unit] =
          result.seconds < 60 ? [result.seconds, "second"] : [Math.ceil(result.seconds / 60), "minute"];
        const time = new Intl.NumberFormat(locale, { style: "unit", unit, unitDisplay: "long" }).format(value);
        return t("app.password.wait", { time });
      }
    }
  };

  const submit = async (event: SubmitEvent) => {
    event.preventDefault();
    if (isSending) return;
    if (!password) return setFailure({ status: "empty" });
    setIsSending(true);
    const result = await startPasswordSession(password);
    setIsSending(false);
    if (result.status !== "ok") return setFailure(result);
    queryClient.clear();
    reopenApp();
  };

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-3.5">
      <Field label={t("app.password.label")} error={failure && textOf(failure)}>
        {(control) => (
          <PasswordInput
            {...control}
            autoFocus
            autoComplete="current-password"
            secretName={t("app.password.name")}
            value={password}
            onValueChange={setPassword}
          />
        )}
      </Field>
      <Button
        type="submit"
        variant="primary"
        aria-disabled={isSending}
        className="w-full desktop:h-9 desktop:text-[13px]"
      >
        {isSending && <LoaderCircle aria-hidden className="size-4 motion-safe:animate-spin" />}
        {t("app.password.submit")}
      </Button>
    </form>
  );
}
