import { useInfiniteQuery, useQueryClient, type InfiniteData } from "@tanstack/react-query";
import { useCallback, useMemo } from "react";
import { queriesUnder } from "@/client/api/query-url";
import {
  getGetRedisKeyUrl,
  getGetRedisOverviewQueryKey,
  getSearchRedisKeysUrl,
  searchRedisKeys,
  type RedisKey,
  type RedisKeyType,
} from "@/client/api/redis";
import type { ApiError } from "@/client/api/request";
import { patternOf } from "@/client/redis/key-pattern";
import { mergeKeys } from "@/client/redis/key-rows";
import { idOf } from "@/client/redis/redis-text";

const PAGE_SIZE = 200;

type KeyPage = Awaited<ReturnType<typeof searchRedisKeys>>;
type KeyPages = InfiniteData<KeyPage, string | null>;
export type RedisAddress = { connectionId: string; database: number };

export function useRedisKeys(
  { connectionId, database }: RedisAddress,
  { search, type }: { search: string; type: RedisKeyType | null },
) {
  const match = patternOf(search);
  const query = useInfiniteQuery<KeyPage, ApiError, KeyPages, readonly unknown[], string | null>({
    queryKey: ["POST", getSearchRedisKeysUrl(connectionId, database), { match, type }],
    queryFn: ({ pageParam, signal }) =>
      searchRedisKeys(connectionId, database, { match, type, cursor: pageParam, limit: PAGE_SIZE }, { signal }),
    initialPageParam: null,
    getNextPageParam: ({ cursor }) => cursor ?? null,
    refetchOnWindowFocus: false,
  });
  const pages = query.data?.pages;
  const keys = useMemo(() => pages && mergeKeys(pages), [pages]);
  return { ...query, keys };
}

export function useRedisKeyCache({ connectionId, database }: RedisAddress) {
  const queryClient = useQueryClient();
  const url = getSearchRedisKeysUrl(connectionId, database);

  const change = useCallback(
    (update: () => RedisKey | undefined, ids: ReadonlySet<string>) =>
      queryClient.setQueriesData<KeyPages>(queriesUnder(url), (data) => {
        if (!data?.pages.some(({ keys }) => keys.some(({ key }) => ids.has(idOf(key))))) return data;
        const pages = data.pages.map((page) => ({
          ...page,
          keys: page.keys.flatMap((item) => (ids.has(idOf(item.key)) ? (update() ?? []) : item)),
        }));
        return { ...data, pages };
      }),
    [queryClient, url],
  );
  const refreshCount = useCallback(
    () => void queryClient.invalidateQueries({ queryKey: getGetRedisOverviewQueryKey(connectionId) }),
    [queryClient, connectionId],
  );

  return useMemo(
    () => ({
      update: (latest: RedisKey) => change(() => latest, new Set([idOf(latest.key)])),
      forget: (ids: ReadonlySet<string>) => {
        change(() => undefined, ids);
        refreshCount();
      },
      reload: () => {
        void queryClient.invalidateQueries(queriesUnder(url));
        refreshCount();
      },
      refresh: () => {
        void queryClient.invalidateQueries(queriesUnder(url));
        void queryClient.invalidateQueries(queriesUnder(getGetRedisKeyUrl(connectionId, database)));
        refreshCount();
      },
    }),
    [change, queryClient, refreshCount, url, connectionId, database],
  );
}
