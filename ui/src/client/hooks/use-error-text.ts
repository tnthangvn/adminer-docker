import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import type { ApiError } from "@/client/api/request";

export function useErrorText() {
  const { t } = useTranslation();
  return (error: ApiError) => {
    const code = errorCodeOf(error);
    return code ? t(`errors.${code}`) : t("app.unreachable");
  };
}
