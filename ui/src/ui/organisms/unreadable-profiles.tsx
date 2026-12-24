import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import { resetProfiles } from "@/client/api/generated/profile/profile";
import type { ApiError } from "@/client/api/request";
import { useErrorText } from "@/client/hooks/use-error-text";
import { EmptyState } from "@/ui/molecules/empty-state";
import { AlertDialog, AlertDialogCancel } from "@/ui/primitives/alert-dialog";
import { Button } from "@/ui/primitives/button";

type UnreadableProfilesProps = { error: ApiError; isRetrying: boolean; onRetry: () => void };

export function UnreadableProfiles({ error, isRetrying, onRetry }: UnreadableProfilesProps) {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const [isAsking, setIsAsking] = useState(false);
  const reload = () => {
    setIsAsking(false);
    onRetry();
  };
  const reset = useMutation<void, ApiError>({
    mutationFn: () => resetProfiles(),
    onSuccess: reload,
    onError: (failure) => {
      if (errorCodeOf(failure) === "STORE.READABLE") reload();
    },
  });

  return (
    <div role="alert">
      <EmptyState
        title={t("connect.savedFailed")}
        action={
          <div className="flex flex-wrap gap-2.5">
            <Button disabled={isRetrying} onClick={onRetry}>
              {t("app.retry")}
            </Button>
            <Button onClick={() => setIsAsking(true)}>{t("connect.startOver")}</Button>
          </div>
        }
      >
        {errorText(error)}
      </EmptyState>
      {isAsking && (
        <AlertDialog
          title={t("connect.reset.title")}
          description={t("connect.reset.text")}
          onCancel={() => setIsAsking(false)}
        >
          {reset.error && (
            <p role="alert" className="text-xs text-bin">
              {errorText(reset.error)}
            </p>
          )}
          <div className="flex flex-wrap gap-2.5">
            <Button variant="primary" disabled={reset.isPending} onClick={() => reset.mutate()}>
              {t("connect.reset.yes")}
            </Button>
            <AlertDialogCancel asChild>
              <Button>{t("connect.reset.no")}</Button>
            </AlertDialogCancel>
          </div>
        </AlertDialog>
      )}
    </div>
  );
}
