import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";
import { errorCodeOf } from "@/client/api/error-code";
import { ErrorCode } from "@/client/api/generated/model";
import type { ApiError } from "@/client/api/request";
import { useErrorText } from "@/client/hooks/use-error-text";
import { databasesPath } from "@/client/paths";
import { ErrorState } from "@/ui/molecules/error-state";

type RequestErrorProps = { error: ApiError; title: string; retrying: boolean; onRetry: () => void };

export function RequestError({ error, title, retrying, onRetry }: RequestErrorProps) {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const { connectionId } = useParams();
  const code = errorCodeOf(error);

  if (code === "AUTH.TOKEN_REQUIRED") {
    return <ErrorState title={t("app.accessNeeded")}>{errorText(error)}</ErrorState>;
  }

  return (
    <ErrorState
      title={title}
      detail={error.info?.error?.message}
      retrying={retrying}
      onRetry={onRetry}
      link={
        connectionId &&
        code === ErrorCode.CONNECTIONDATABASE_NOT_FOUND && (
          <Link to={databasesPath(connectionId)} className="text-link hover:underline">
            {t("browse.databases.all")}
          </Link>
        )
      }
    >
      {errorText(error)}
    </ErrorState>
  );
}
