import { useInfiniteQuery } from "@tanstack/react-query";
import { getGetRedisKeyUrl, getRedisKey, type RedisText } from "@/client/api/redis";
import type { ApiError } from "@/client/api/request";
import type { RedisAddress } from "@/client/hooks/use-redis-keys";

const PAGE_SIZE = 100;
const TEXT_LIMIT = 65_536;

type KeyContent = Awaited<ReturnType<typeof getRedisKey>>;

export function useRedisKey({ connectionId, database }: RedisAddress, key: RedisText) {
  return useInfiniteQuery<KeyContent, ApiError, KeyContent | undefined, readonly unknown[], string | null>({
    queryKey: ["POST", getGetRedisKeyUrl(connectionId, database), key],
    queryFn: ({ pageParam, signal }) =>
      getRedisKey(
        connectionId,
        database,
        { key, cursor: pageParam, limit: PAGE_SIZE, textLimit: TEXT_LIMIT },
        { signal },
      ),
    initialPageParam: null,
    getNextPageParam: ({ cursor }) => cursor ?? null,
    refetchOnWindowFocus: false,
    select: ({ pages }) => {
      const latest = pages.at(-1);
      return latest && { ...latest, entries: pages.flatMap(({ entries }) => entries) };
    },
  });
}
