import { compareNames, type SchemaModel, type TableNode } from "@/client/schema-layout/model";

export type TableGroup = { key: string; name: string | null; tables: string[] };

type Community = { members: string[]; degree: number; edges: Map<number, number> };

const MAX_MERGED = 24;
const MAX_WITH_LEFTOVERS = 32;
const MAX_LEFTOVER = 2;

export const UNLINKED_GROUP = "";

export function groupTables(model: SchemaModel): TableGroup[] {
  const linked: string[] = [];
  const unlinked: string[] = [];
  for (const table of model.tables.values()) (neighbours(table).size ? linked : unlinked).push(table.name);

  const depth = sharedPrefixDepth(linked);
  const communities = mergeCommunities(model, linked, depth);
  const groups = settleLeftovers(communities)
    .map(({ members, anchorFrom }) => {
      const anchor = pickAnchor(model, anchorFrom);
      return {
        key: anchorFrom === members ? anchor : members.toSorted(compareNames)[0]!,
        name: commonWord(members, depth) ?? anchor,
        tables: orderFrom(model, members, anchor),
      };
    })
    .sort((a, b) => b.tables.length - a.tables.length || compareNames(a.key, b.key));

  const seen = new Map<string, number>();
  const named: TableGroup[] = groups.map((group) => {
    const count = (seen.get(group.name) ?? 0) + 1;
    seen.set(group.name, count);
    return count > 1 ? { ...group, name: `${group.name} ${count}` } : group;
  });
  if (unlinked.length) named.push({ key: UNLINKED_GROUP, name: null, tables: unlinked });
  return named;
}

function neighbours(table: TableNode): Set<string> {
  const names = new Set([...table.outgoing.map((link) => link.to), ...table.incoming.map((link) => link.from)]);
  names.delete(table.name);
  return names;
}

function referrerCount(table: TableNode, within?: Set<string>): number {
  const names = new Set(table.incoming.map((link) => link.from));
  names.delete(table.name);
  return within ? [...names].filter((name) => within.has(name)).length : names.size;
}

function mergeCommunities(model: SchemaModel, linked: string[], depth: number): Map<number, Community> {
  const index = new Map(linked.map((name, position) => [name, position]));
  const communities = new Map<number, Community>(
    linked.map((name, position) => [position, { members: [name], degree: 0, edges: new Map() }]),
  );
  let total = 0;

  for (const link of model.links) {
    if (link.from === link.to) continue;
    const from = index.get(link.from)!;
    const to = index.get(link.to)!;
    const sameWord = stem(wordAt(link.from, depth)) === stem(wordAt(link.to, depth));
    const weight = (sameWord ? 2 : 1) / Math.sqrt(referrerCount(model.tables.get(link.to)!));
    addEdge(communities.get(from)!, to, weight);
    addEdge(communities.get(to)!, from, weight);
    total += weight;
  }

  for (let pair = bestMerge(communities, total); pair; pair = bestMerge(communities, total)) {
    const [a, b] = pair;
    const kept = communities.get(a)!;
    const gone = communities.get(b)!;
    communities.delete(b);
    kept.members.push(...gone.members);
    kept.degree += gone.degree;
    kept.edges.delete(b);
    for (const [other, weight] of gone.edges) {
      if (other === a) continue;
      const merged = (kept.edges.get(other) ?? 0) + weight;
      kept.edges.set(other, merged);
      communities.get(other)!.edges.delete(b);
      communities.get(other)!.edges.set(a, merged);
    }
  }
  return communities;
}

function addEdge(community: Community, other: number, weight: number) {
  community.edges.set(other, (community.edges.get(other) ?? 0) + weight);
  community.degree += weight;
}

function bestMerge(communities: Map<number, Community>, total: number): [number, number] | null {
  let bestGain = 1e-9;
  let best: [number, number] | null = null;
  for (const [a, community] of communities) {
    for (const [b, weight] of community.edges) {
      if (b < a) continue;
      const other = communities.get(b)!;
      if (community.members.length + other.members.length > MAX_MERGED) continue;
      const gain = weight / total - (community.degree * other.degree) / (2 * total * total);
      if (gain > bestGain) {
        bestGain = gain;
        best = [a, b];
      }
    }
  }
  return best;
}

function settleLeftovers(communities: Map<number, Community>): { members: string[]; anchorFrom: string[] }[] {
  const settled = new Map<number, string[]>();
  for (const [i, { members }] of communities) if (members.length > MAX_LEFTOVER) settled.set(i, members);

  const alone: string[][] = [];
  const waiting = new Map<number, string[]>();
  for (const [i, { members, edges }] of communities) {
    if (settled.has(i)) continue;
    const [target] = [...edges].filter(([other]) => settled.has(other)).sort((a, b) => b[1] - a[1] || a[0] - b[0]);
    if (!target) {
      alone.push(members);
      continue;
    }
    const home = settled.get(target[0])!;
    if (home.length + members.length <= MAX_WITH_LEFTOVERS) home.push(...members);
    else waiting.set(target[0], [...(waiting.get(target[0]) ?? []), ...members]);
  }

  const result = [...settled.values(), ...alone].map((members) => ({ members, anchorFrom: members }));
  for (const [target, members] of waiting) {
    members.sort(compareNames);
    const size = Math.ceil(members.length / Math.ceil(members.length / MAX_MERGED));
    for (let start = 0; start < members.length; start += size) {
      result.push({ members: members.slice(start, start + size), anchorFrom: settled.get(target)! });
    }
  }
  return result;
}

function pickAnchor(model: SchemaModel, members: string[]): string {
  const within = new Set(members);
  const ranked = members.map((name) => {
    const table = model.tables.get(name)!;
    return { name, inner: referrerCount(table, within), all: referrerCount(table) };
  });
  ranked.sort((a, b) => b.inner - a.inner || b.all - a.all || compareNames(a.name, b.name));
  return ranked[0]!.name;
}

function orderFrom(model: SchemaModel, members: string[], anchor: string): string[] {
  const left = new Set(members.toSorted(compareNames));
  const ordered: string[] = [];
  const queue = left.has(anchor) ? [anchor] : [];
  while (left.size) {
    const name = queue.shift() ?? left.values().next().value!;
    if (!left.delete(name)) continue;
    ordered.push(name);
    queue.push(...[...neighbours(model.tables.get(name)!)].filter((other) => left.has(other)).sort(compareNames));
  }
  return ordered;
}

function words(name: string): string[] {
  return name.split(/[^\p{L}\p{N}]+|(?<=[\p{Ll}\p{N}])(?=\p{Lu})/u).filter(Boolean);
}

function wordAt(name: string, depth: number): string {
  const all = words(name);
  return all[Math.min(depth, all.length - 1)] ?? name;
}

function stem(word: string): string {
  return word
    .toLowerCase()
    .replace(/ies$/, "y")
    .replace(/(?<=.{3})s$/, "");
}

function mostCommon(values: string[]): { value: string; count: number } | null {
  const counts = new Map<string, number>();
  for (const value of values) counts.set(value, (counts.get(value) ?? 0) + 1);
  const [top] = [...counts].sort((a, b) => b[1] - a[1] || a[0].length - b[0].length || compareNames(a[0], b[0]));
  return top ? { value: top[0], count: top[1] } : null;
}

function sharedPrefixDepth(names: string[]): number {
  let depth = 0;
  while (depth < 3 && names.length > 8) {
    const top = mostCommon(names.map((name) => stem(wordAt(name, depth))));
    if (!top || top.count <= names.length * 0.6) break;
    depth += 1;
  }
  return depth;
}

function commonWord(names: string[], depth: number): string | null {
  const top = mostCommon(names.map((name) => stem(wordAt(name, depth))));
  if (!top || top.count < 2 || top.count < names.length / 2) return null;
  const spellings = names.map((name) => wordAt(name, depth)).filter((word) => stem(word) === top.value);
  return mostCommon(spellings)!.value;
}
