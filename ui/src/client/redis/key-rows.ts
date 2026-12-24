import type { RedisKey } from "@/client/api/redis";
import { idOf } from "@/client/redis/redis-text";

export type KeyRow =
  | { kind: "key"; id: string; depth: number; label: string; item: RedisKey }
  | { kind: "group"; id: string; depth: number; label: string; ids: string[]; isOpen: boolean };

const SEPARATOR = ":";
const names = new Intl.Collator("en", { numeric: true });

export function mergeKeys(pages: readonly { keys: RedisKey[] }[]): RedisKey[] {
  const byId = new Map(pages.flatMap(({ keys }) => keys.map((item) => [idOf(item.key), item] as const)));
  return [...byId.values()].sort((a, b) => names.compare(a.key.text, b.key.text));
}

export const flatRows = (keys: readonly RedisKey[]): KeyRow[] => keys.map((item) => keyRow(item, 0, 0));

export function groupedRows(keys: readonly RedisKey[], open: ReadonlySet<string>): KeyRow[] {
  const rows: KeyRow[] = [];
  addRows(rows, keys, 0, 0, open);
  return rows;
}

const keyRow = (item: RedisKey, start: number, depth: number): KeyRow => ({
  kind: "key",
  id: idOf(item.key),
  depth,
  label: item.key.text.slice(start) || item.key.text,
  item,
});

const endOfPrefix = ({ key }: RedisKey, start: number) =>
  key.encoding === "utf8" ? key.text.indexOf(SEPARATOR, start) + 1 : 0;

function addRows(rows: KeyRow[], keys: readonly RedisKey[], start: number, depth: number, open: ReadonlySet<string>) {
  const buckets = new Map<string, RedisKey[]>();
  for (const item of keys) {
    const end = endOfPrefix(item, start);
    const bucket = end > 0 ? item.key.text.slice(0, end) : `\0${idOf(item.key)}`;
    const members = buckets.get(bucket);
    if (members) members.push(item);
    else buckets.set(bucket, [item]);
  }
  for (const [bucket, members] of buckets) {
    const [first] = members;
    if (!first) continue;
    if (members.length === 1) {
      rows.push(keyRow(first, start, depth));
      continue;
    }
    const prefix = sharedPrefix(members, first, bucket);
    const isOpen = open.has(prefix);
    rows.push({
      kind: "group",
      id: prefix,
      depth,
      label: prefix.slice(start),
      ids: members.map(({ key }) => idOf(key)),
      isOpen,
    });
    if (isOpen) addRows(rows, members, prefix.length, depth + 1, open);
  }
}

function sharedPrefix(members: readonly RedisKey[], first: RedisKey, prefix: string): string {
  const end = endOfPrefix(first, prefix.length);
  const longer = first.key.text.slice(0, end);
  return end > 0 && members.every(({ key }) => key.text.startsWith(longer))
    ? sharedPrefix(members, first, longer)
    : prefix;
}
