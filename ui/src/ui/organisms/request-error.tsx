import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import type { ApiError } from "@/client/api/request";
import { useErrorText } from "@/client/hooks/use-error-text";
import { ErrorState } from "@/ui/molecules/error-state";

type RequestErrorProps = { error: ApiError; title: string; retrying: boolean; onRetry: () => void };

export function RequestError({ error, title, retrying, onRetry }: RequestErrorProps) {
  const { t } = useTranslation();
  const errorText = useErrorText();

  if (errorCodeOf(error) === "AUTH.TOKEN_REQUIRED") {
    return <ErrorState title={t("app.accessNeeded")}>{errorText(error)}</ErrorState>;
  }

  return (
    <ErrorState title={title} detail={error.info?.error?.message} retrying={retrying} onRetry={onRetry}>
      {errorText(error)}
    </ErrorState>
  );
}
