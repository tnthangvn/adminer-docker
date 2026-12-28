import type { ListedGroup, ListedGroups } from "@/client/table-groups";

const OTHER_GROUP = "";
const SEPARATOR = /[-_. ]/;

export function groupDatabases(names: readonly string[]): ListedGroups {
  const other: ListedGroup = { key: OTHER_GROUP, name: null, size: 0 };
  const alike = new Map<string, string[]>();
  for (const name of names) {
    const key = name.split(SEPARATOR)[0]!.toLowerCase();
    alike.set(key, [...(alike.get(key) ?? []), name]);
  }

  const named: ListedGroup[] = [];
  const groupOf = new Map<string, ListedGroup>();
  for (const [key, members] of alike) {
    const isGroup = key !== OTHER_GROUP && members.length > 1;
    const spellings = new Set(members.map((name) => name.split(SEPARATOR)[0]!));
    const group = isGroup ? { key, name: spellings.size === 1 ? [...spellings][0]! : key, size: 0 } : other;
    if (isGroup) named.push(group);
    group.size += members.length;
    for (const name of members) groupOf.set(name, group);
  }
  named.sort((a, b) => b.size - a.size || a.key.localeCompare(b.key));
  return { groups: [...named, other].filter(({ size }) => size > 0), groupOf };
}
