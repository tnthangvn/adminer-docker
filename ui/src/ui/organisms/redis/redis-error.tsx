import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import type { ApiError } from "@/client/api/request";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";

export function RedisError({ error }: { error: ApiError }) {
  const { t } = useTranslation();
  if (errorCodeOf(error) !== "ROW.CHANGED") return <MutationError error={error} />;
  return (
    <div role="alert" className="text-xs text-bin">
      {t("redis.key.changed")}
    </div>
  );
}
