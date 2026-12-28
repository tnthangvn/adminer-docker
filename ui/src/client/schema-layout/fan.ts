import type { Box } from "@/client/schema-layout/layout";
import { compareNames } from "@/client/schema-layout/model";
import { HEAD_HEIGHT, HEAD_PORT } from "@/client/schema-layout/place";
import type { RoutedWire } from "@/client/schema-layout/route";

type Point = [number, number];
type Leg = { heading: number; length: number };
type Strand = { wire: RoutedWire; points: Point[]; tree: string; legs: Leg[]; rank: number; room: number };
type Piece = { strand: Strand; index: number };
type Lane = { at: number; low: number; high: number; pieces: Piece[] };
type Cluster = { lanes: Lane[]; count: number; centre: number };
type Room = { low: number; high: number };

export type FannedWire = RoutedWire & { startRoom: number; endRoom: number; room: number };

const SAME = 0.01;
const TOUCHING = 1;
const FREE = 400;
const CLEAR_OF_MARKS = 24;
const CLEAR_OF_CARDS = 9;
const CLEAR_ABOVE = 5;
const READABLE = 3;
const ROW_ROOM = 14;
const ALONE = 20;

export function pathLength(points: readonly Point[]): number {
  return points.slice(1).reduce((sum, [x, y], i) => sum + Math.abs(x - points[i]![0]) + Math.abs(y - points[i]![1]), 0);
}

export function treeOf({ link, end }: RoutedWire): string {
  return JSON.stringify([link.to, end.side]);
}

export function legsFromParent(points: readonly Point[]): Leg[] {
  const legs: Leg[] = [];
  for (let i = points.length - 1; i > 0; i -= 1) {
    const [x, y] = points[i]!;
    const [nextX, nextY] = points[i - 1]!;
    const length = Math.abs(nextX - x) + Math.abs(nextY - y);
    if (length < SAME) continue;
    const heading = Math.abs(nextX - x) > Math.abs(nextY - y) ? (nextX > x ? 1 : 3) : nextY > y ? 2 : 0;
    const last = legs.at(-1);
    if (last?.heading === heading) last.length += length;
    else legs.push({ heading, length });
  }
  return legs;
}

export function partWays(a: Leg[], b: Leg[]): { order: number; common: number } {
  let common = 0;
  const turn = (from: Leg | undefined, to: Leg | undefined) => {
    if (!from || !to) return 0;
    const quarter = (to.heading - from.heading + 4) % 4;
    return quarter === 3 ? -1 : quarter;
  };
  for (let i = 0; ; i += 1) {
    const [p, q] = [a[i], b[i]];
    if (!p || !q || p.heading !== q.heading) {
      return { order: Math.sign(turn(a[i - 1], p) - turn(b[i - 1], q)), common };
    }
    common += Math.min(p.length, q.length);
    if (p.length < q.length - SAME) return { order: turn(p, a[i + 1]), common };
    if (q.length < p.length - SAME) return { order: -turn(q, b[i + 1]), common };
  }
}

export function fanOut(wires: readonly RoutedWire[], cards: ReadonlyMap<string, Box>, gap: number): FannedWire[] {
  const strands = wires.map((wire): Strand => ({
    wire,
    points: wire.points.map(([x, y]): Point => [x, y]),
    tree: treeOf(wire),
    legs: legsFromParent(wire.points),
    rank: 0,
    room: ALONE,
  }));
  const trees = groupBy(strands, ({ tree }) => tree);
  for (const members of trees.values()) {
    members.sort((a, b) => partWays(a.legs, b.legs).order || compareNames(a.wire.link.id, b.wire.link.id));
    members.forEach((strand, rank) => (strand.rank = rank));
    for (const strand of members) if (strand.points.length === 2) bendStraight(strand, members);
  }

  const obstacles = [...cards.values()];
  const upright: Piece[] = [];
  const level: Piece[] = [];
  for (const strand of strands) {
    for (let index = 1; index < strand.points.length - 2; index += 1) {
      (index % 2 ? upright : level).push({ strand, index });
    }
  }
  const moves: [Piece, 0 | 1, number][] = [];
  for (const cluster of clustersOf(lanesOf(upright, 0), gap)) {
    settle(
      cluster,
      gap,
      (count) => roomBeside(cluster, obstacles, count, gap),
      (piece, at) => moves.push([piece, 0, at]),
    );
  }
  for (const cluster of clustersOf(lanesOf(level, 1), gap)) {
    settle(
      cluster,
      gap,
      () => roomBetween(cluster, obstacles),
      (piece, at) => moves.push([piece, 1, at]),
    );
  }
  for (const [{ strand, index }, axis, at] of moves) {
    strand.points[index]![axis] = at;
    strand.points[index + 1]![axis] = at;
  }

  const endRoom = fanPorts(trees, strands, cards, gap);
  const startRoom = fanStarts(strands, gap);
  return strands.map((strand) => {
    const { wire, points } = strand;
    const ends = [startRoom.get(strand) ?? ALONE, endRoom.get(strand) ?? ALONE] as const;
    return {
      link: wire.link,
      points: withoutRepeats(points),
      start: { ...wire.start, y: points[0]![1] },
      end: { ...wire.end, y: points.at(-1)![1] },
      startRoom: ends[0],
      endRoom: ends[1],
      room: Math.min(strand.room, ...ends),
    };
  });
}

function groupBy<Item>(items: readonly Item[], keyOf: (item: Item) => string): Map<string, Item[]> {
  const groups = new Map<string, Item[]>();
  for (const item of items) {
    const key = keyOf(item);
    const group = groups.get(key);
    if (group) group.push(item);
    else groups.set(key, [item]);
  }
  return groups;
}

function bendStraight(strand: Strand, members: Strand[]) {
  if (members.length < 2) return;
  const [[startX, y], [endX]] = strand.points as [Point, Point];
  const [left, right] = [Math.min(startX, endX), Math.max(startX, endX)];
  const trunk = members.map(({ points }) => points.at(-2)![0]).find((x) => left < x && x < right);
  const x = trunk ?? (left + right) / 2;
  strand.points = [
    [startX, y],
    [x, y],
    [x, y],
    [endX, y],
  ];
}

function lanesOf(pieces: Piece[], axis: 0 | 1): Lane[] {
  const along = axis ? 0 : 1;
  const lanes: Lane[] = [];
  const alike = groupBy(pieces, ({ strand, index }) => {
    const [from, to] = [strand.points[index]!, strand.points[index + 1]!];
    return `${strand.tree}:${Math.round(from[axis] * 10)}:${Math.sign(to[along] - from[along])}`;
  });
  for (const group of alike.values()) {
    const spans = group.map((piece): Lane => {
      const [from, to] = [piece.strand.points[piece.index]!, piece.strand.points[piece.index + 1]!];
      const [low, high] = [Math.min(from[along], to[along]), Math.max(from[along], to[along])];
      return { at: from[axis], low, high, pieces: [piece] };
    });
    spans.sort((a, b) => a.low - b.low);
    let open: Lane | undefined;
    for (const span of spans) {
      if (open && span.low < open.high - SAME) {
        open.high = Math.max(open.high, span.high);
        open.pieces.push(...span.pieces);
      } else lanes.push((open = span));
    }
  }
  for (const lane of lanes) {
    const { strand, index } = lane.pieces[0]!;
    const outward = Math.sign(strand.points[index]![along] - strand.points[index + 1]![along]);
    const direction = axis ? outward : -outward;
    lane.pieces.sort((a, b) => (a.strand.rank - b.strand.rank) * (direction || 1));
  }
  return lanes;
}

function clustersOf(lanes: Lane[], gap: number): Cluster[] {
  let clusters = lanes
    .map((lane): Cluster => ({ lanes: [lane], count: lane.pieces.length, centre: lane.at }))
    .sort((a, b) => a.centre - b.centre);
  const meet = (a: Cluster, b: Cluster) =>
    Math.abs(a.centre - b.centre) < ((a.count + b.count) / 2) * gap - SAME &&
    a.lanes.some((one) => b.lanes.some((two) => one.low < two.high - TOUCHING && two.low < one.high - TOUCHING));
  for (let merged = true; merged;) {
    merged = false;
    const next: Cluster[] = [];
    for (const cluster of clusters) {
      const other = next.findLast((candidate) => meet(candidate, cluster));
      if (!other) {
        next.push(cluster);
        continue;
      }
      const count = other.count + cluster.count;
      other.centre = (other.centre * other.count + cluster.centre * cluster.count) / count;
      other.count = count;
      other.lanes.push(...cluster.lanes);
      merged = true;
    }
    clusters = next;
  }
  return clusters;
}

function settle(
  { lanes, count, centre }: Cluster,
  gap: number,
  roomFor: (count: number) => Room,
  place: (piece: Piece, at: number) => void,
) {
  if (count < 2) return;
  const { low, high } = roomFor(count);
  const step = Math.min(gap, Math.max(0, high - low) / (count - 1));
  const width = step * (count - 1);
  let at = Math.max(low, Math.min(high - width, centre - width / 2));
  for (const lane of lanes.sort((a, b) => a.at - b.at)) {
    for (const piece of lane.pieces) {
      place(piece, at);
      piece.strand.room = Math.min(piece.strand.room, step);
      at += step;
    }
  }
}

function spanOf({ lanes }: Cluster): Room {
  return { low: Math.min(...lanes.map(({ low }) => low)), high: Math.max(...lanes.map(({ high }) => high)) };
}

function roomBeside(cluster: Cluster, cards: Box[], count: number, gap: number): Room {
  const { low, high } = spanOf(cluster);
  let left = cluster.centre - FREE;
  let right = cluster.centre + FREE;
  for (const card of cards) {
    if (card.y > high || card.y + card.height < low) continue;
    if (card.x + card.width <= cluster.centre) left = Math.max(left, card.x + card.width);
    else if (card.x >= cluster.centre) right = Math.min(right, card.x);
  }
  const roomy = right - left - CLEAR_OF_MARKS * 2 >= Math.min(gap, READABLE) * (count - 1);
  const inset = roomy ? CLEAR_OF_MARKS : CLEAR_OF_CARDS;
  return { low: left + inset, high: right - inset };
}

function roomBetween(cluster: Cluster, cards: Box[]): Room {
  const { low, high } = spanOf(cluster);
  let top = cluster.centre - FREE;
  let bottom = cluster.centre + FREE;
  for (const card of cards) {
    if (card.x > high || card.x + card.width < low) continue;
    if (card.y + card.height <= cluster.centre) top = Math.max(top, card.y + card.height);
    else if (card.y >= cluster.centre) bottom = Math.min(bottom, card.y);
  }
  return { low: top + CLEAR_ABOVE, high: bottom - CLEAR_ABOVE };
}

function fanPorts(
  trees: Map<string, Strand[]>,
  strands: Strand[],
  cards: ReadonlyMap<string, Box>,
  gap: number,
): Map<Strand, number> {
  const rooms = new Map<Strand, number>();
  for (const members of trees.values()) {
    if (members.length < 2) continue;
    const { link, end } = members[0]!.wire;
    const card = cards.get(link.to)!;
    const top = card.y + CLEAR_ABOVE;
    let free: Room[] = [{ low: top, high: card.y + HEAD_HEIGHT - CLEAR_ABOVE }];
    if (lengthOf(free) / (members.length - 1) < gap) {
      const rows = strands
        .filter(({ wire }) => wire.link.from === link.to && wire.start.side === end.side)
        .map(({ wire }) => wire.start.y);
      free = without({ low: top, high: card.y + card.height - CLEAR_ABOVE * 2 }, rows);
    }
    const room = lengthOf(free);
    const step = Math.min(gap, room / (members.length - 1));
    const width = step * (members.length - 1);
    const first = Math.max(0, Math.min(room - width, HEAD_PORT - CLEAR_ABOVE - width / 2));
    members.forEach((strand, i) => {
      const y = pointAlong(free, first + step * (end.side < 0 ? members.length - 1 - i : i));
      const { points } = strand;
      points.at(-1)![1] = y;
      points.at(-2)![1] = y;
      rooms.set(strand, step);
    });
  }
  return rooms;
}

const lengthOf = (rooms: Room[]) => rooms.reduce((sum, { low, high }) => sum + high - low, 0);

function without({ low, high }: Room, rows: number[]): Room[] {
  const rooms: Room[] = [];
  let from = low;
  for (const row of rows.toSorted((a, b) => a - b)) {
    if (row - ROW_ROOM > from) rooms.push({ low: from, high: row - ROW_ROOM });
    from = Math.max(from, row + ROW_ROOM);
  }
  if (high > from) rooms.push({ low: from, high });
  return rooms.length ? rooms : [{ low, high }];
}

function pointAlong(rooms: Room[], distance: number): number {
  let left = distance;
  for (const { low, high } of rooms) {
    if (left <= high - low + SAME) return low + left;
    left -= high - low;
  }
  return rooms.at(-1)!.high;
}

function fanStarts(strands: Strand[], gap: number): Map<Strand, number> {
  const rooms = new Map<Strand, number>();
  const together = groupBy(strands, ({ wire }) => JSON.stringify([wire.link.from, wire.start.side, wire.start.y]));
  for (const members of together.values()) {
    if (members.length < 2) continue;
    const { side } = members[0]!.wire.start;
    const rise = ({ points }: Strand) => (points.length > 2 ? Math.sign(points[2]![1] - points[1]![1]) : 0);
    members.sort((a, b) => rise(a) - rise(b) || (a.rank - b.rank) * -side);
    const step = Math.min(gap, ROW_ROOM / (members.length - 1));
    members.forEach((strand, i) => {
      const y = strand.wire.start.y + (i - (members.length - 1) / 2) * step;
      strand.points[0]![1] = y;
      strand.points[1]![1] = y;
      rooms.set(strand, step);
    });
  }
  return rooms;
}

function withoutRepeats(points: Point[]): Point[] {
  return points.filter(([x, y], i) => {
    const before = points[i - 1];
    return !before || Math.abs(before[0] - x) + Math.abs(before[1] - y) > SAME;
  });
}
