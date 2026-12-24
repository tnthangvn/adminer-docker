import { RedisKeyType, type RedisText } from "@/client/api/redis";
import type { LosesChanges } from "@/client/hooks/use-unsaved-changes";
import { idOf, textOf } from "@/client/redis/redis-text";

export type KeyView = { search: string; type: RedisKeyType | null; key: RedisText | undefined; isNew: boolean };

export function readKeyView(address: string): KeyView {
  const params = new URLSearchParams(address);
  const key = textOf(params.get("key"));
  return {
    search: params.get("search") ?? "",
    type: Object.values(RedisKeyType).find((type) => type === params.get("type")) ?? null,
    key,
    isNew: !key && params.has("new"),
  };
}

export function writeKeyView({ search, type, key, isNew }: KeyView): string {
  const params = new URLSearchParams({
    ...(search && { search }),
    ...(type && { type }),
    ...(key && { key: idOf(key) }),
    ...(isNew && { new: "" }),
  });
  return params.size > 0 ? `?${params}` : "";
}

const panelOf = (address: string) => writeKeyView({ ...readKeyView(address), search: "", type: null });

export const leavesPanel: LosesChanges = (from, to) =>
  from.pathname !== to.pathname || panelOf(from.search) !== panelOf(to.search);
