import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { useGetRedisOverview } from "@/client/api/redis";
import { formatBytes, formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { redisKeysPath } from "@/client/paths";
import { RequestError } from "@/ui/organisms/request-error";
import { Skeleton } from "@/ui/primitives/skeleton";

const ROW = "flex min-h-11 items-center justify-between gap-4 px-4 desktop:min-h-9";

export function RedisDatabases({ connectionId }: { connectionId: string }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const { data, error, isFetching, refetch } = useGetRedisOverview(connectionId);

  if (error) {
    return (
      <RequestError
        error={error}
        title={t("redis.databases.loadFailed")}
        retrying={isFetching}
        onRetry={() => refetch()}
      />
    );
  }

  const facts = [
    data?.version && t("redis.databases.version", { version: data.version }),
    data?.usedMemoryBytes != null && t("redis.databases.memory", { size: formatBytes(data.usedMemoryBytes, locale) }),
  ].filter(Boolean);
  const amountOf = (keys: number) =>
    keys === 0
      ? t("redis.databases.empty")
      : t("redis.databases.keys", { count: keys, value: formatNumber(keys, locale) });

  return (
    <div className="flex flex-col gap-3">
      <p className="text-muted">{data ? facts.join(", ") : <Skeleton className="w-48" />}</p>
      <ul aria-busy={!data} className="divide-y divide-rule overflow-hidden rounded-lg border border-edge bg-panel">
        {data
          ? data.databases.map(({ index, keys }) => (
              <li key={index}>
                <Link
                  to={redisKeysPath(connectionId, index)}
                  className={`${ROW} text-link -outline-offset-2! hover:bg-raise`}
                >
                  {t("redis.databases.name", { index })}
                  {keys != null && <span className={keys ? "text-num" : "text-muted"}>{amountOf(keys)}</span>}
                </Link>
              </li>
            ))
          : Array.from({ length: 6 }, (_, index) => (
              <li key={index} className={ROW}>
                <Skeleton className="w-24" />
              </li>
            ))}
      </ul>
    </div>
  );
}
