import type { Connection } from "@/client/api/generated/model";

export { ErrorCode, RedisKeyType, System } from "@/client/api/generated/model";
export type { ErrorBody, RedisEntry, RedisKey, RedisText } from "@/client/api/generated/model";
export {
  getGetRedisKeyUrl,
  getGetRedisOverviewQueryKey,
  getRedisKey,
  getSearchRedisKeysUrl,
  searchRedisKeys,
  useDeleteRedisKeys,
  useExpireRedisKey,
  useGetRedisOverview,
  useRenameRedisKey,
  useRunRedisCommand,
  useSetRedisKey,
  useUpdateRedisEntries,
} from "@/client/api/generated/redis/redis";

export const servesKeys = (connection: object | undefined) =>
  (connection as Partial<Connection> | undefined)?.capabilities?.keys;
