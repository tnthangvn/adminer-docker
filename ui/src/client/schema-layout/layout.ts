import { type FannedWire, fanOut, legsFromParent, partWays, pathLength, treeOf } from "@/client/schema-layout/fan";
import type { TableGroup } from "@/client/schema-layout/groups";
import { compareNames, type SchemaModel } from "@/client/schema-layout/model";
import {
  GROUP_PADDING,
  type PlacedCard,
  type PlacedGroup,
  placeGroups,
  type Placement,
  shownColumns,
} from "@/client/schema-layout/place";
import { type RoutedWire, type Routing, routeWires } from "@/client/schema-layout/route";

export type Box = { x: number; y: number; width: number; height: number };
export type SchemaCard = Box & Pick<PlacedCard, "name" | "group">;
export type SchemaGroupBox = Box & Pick<PlacedGroup, "key" | "name" | "count">;
export type SchemaWire = FannedWire & { path: string; ownPath: string; trunkPath: string; endsShared: boolean };
export type SchemaLayout = {
  width: number;
  height: number;
  cards: Map<string, SchemaCard>;
  groups: SchemaGroupBox[];
  wires: SchemaWire[];
};

const MARGIN = 10;
const CORNER = 7;
const WHOLE_ROW = 20;
const GROUP_GAPS = [70, 130, 210];

export function layoutSchema(
  model: SchemaModel,
  groups: TableGroup[],
  options: { allColumns: boolean; aspect: number },
): SchemaLayout {
  const { placement, ...routing } = arrangeWithRoom(model, groups, options);
  return settleLayout(placement, routing);
}

export function settleLayout(placement: Placement, { columnX, wires }: Routing, lineGap = 0): SchemaLayout {
  const { cardWidth } = placement;

  const boxes = placement.groups.map(({ key, name, count, column, columns, y, height }) => {
    const x = columnX[column]! - GROUP_PADDING;
    return { key, name, count, x, y, width: columnX[column + columns - 1]! + cardWidth + GROUP_PADDING - x, height };
  });
  const xs = [
    ...boxes.flatMap((box) => [box.x, box.x + box.width]),
    ...wires.flatMap(({ points }) => points.map(([x]) => x)),
  ];
  const ys = [
    ...boxes.flatMap((box) => [box.y, box.y + box.height]),
    ...wires.flatMap(({ points }) => points.map(([, y]) => y)),
  ];
  const left = lowest(xs) - MARGIN;
  const top = lowest(ys) - MARGIN;

  const cards = new Map(
    placement.cards.map(({ name, group, column, y, height }): [string, SchemaCard] => [
      name,
      { name, group, x: columnX[column]! - left, y: y - top, width: cardWidth, height },
    ]),
  );
  const moved = wires.map((wire) => ({
    link: wire.link,
    points: wire.points.map(([x, y]): [number, number] => [x - left, y - top]),
    start: { ...wire.start, x: wire.start.x - left, y: wire.start.y - top },
    end: { ...wire.end, x: wire.end.x - left, y: wire.end.y - top },
  }));

  return {
    width: boxes.length ? -lowest(xs.map((x) => -x)) + MARGIN - left : 0,
    height: boxes.length ? -lowest(ys.map((y) => -y)) + MARGIN - top : 0,
    cards,
    groups: boxes.map((box) => ({ ...box, x: box.x - left, y: box.y - top })),
    wires: lineGap ? spreadWires(moved, cards, lineGap) : drawWires(moved),
  };
}

export function spreadWires(wires: readonly RoutedWire[], cards: ReadonlyMap<string, Box>, gap: number): SchemaWire[] {
  return fanOut(wires, cards, gap).map((wire) => {
    const path = roundedPath(wire.points);
    return { ...wire, path, ownPath: path, trunkPath: "", endsShared: false };
  });
}

function drawWires(wires: RoutedWire[]): SchemaWire[] {
  const trees = new Map<string, { wire: RoutedWire; legs: ReturnType<typeof legsFromParent> }[]>();
  for (const wire of wires) {
    const key = treeOf(wire);
    trees.set(key, [...(trees.get(key) ?? []), { wire, legs: legsFromParent(wire.points) }]);
  }
  const shared = new Map<RoutedWire, { before: number; most: number }>();
  for (const members of trees.values()) {
    members.sort((a, b) => partWays(a.legs, b.legs).order || compareNames(a.wire.link.id, b.wire.link.id));
    members.forEach(({ wire, legs }, i) => {
      const [before, after] = [members[i - 1], members[i + 1]].map((other) =>
        other ? partWays(legs, other.legs).common : 0,
      ) as [number, number];
      shared.set(wire, { before, most: Math.max(before, after) });
    });
  }
  return wires.map((wire) => {
    const whole = pathLength(wire.points);
    const { before, most } = shared.get(wire)!;
    return {
      ...wire,
      startRoom: WHOLE_ROW,
      endRoom: WHOLE_ROW,
      room: WHOLE_ROW,
      path: roundedPath(wire.points),
      ownPath: roundedPath(partOf(wire.points, 0, most ? whole - most + CORNER : whole)),
      endsShared: most > 0,
      trunkPath: roundedPath(partOf(wire.points.toReversed(), before, most)),
    };
  });
}

function partOf(points: [number, number][], from: number, to: number): [number, number][] {
  const part: [number, number][] = [];
  let passed = 0;
  points.slice(1).forEach(([nextX, nextY], i) => {
    const [x, y] = points[i]!;
    const length = Math.abs(nextX - x) + Math.abs(nextY - y);
    const [low, high] = [Math.max(from, passed), Math.min(to, passed + length)];
    if (high > low) {
      const at = (distance: number): [number, number] => {
        const share = (distance - passed) / length;
        return [x + (nextX - x) * share, y + (nextY - y) * share];
      };
      if (part.length === 0) part.push(at(low));
      part.push(at(high));
    }
    passed += length;
  });
  return part;
}

function arrangeWithRoom(
  model: SchemaModel,
  groups: TableGroup[],
  options: { allColumns: boolean; aspect: number },
): Routing & { placement: Placement } {
  let best: (Routing & { placement: Placement }) | null = null;
  for (const groupGap of GROUP_GAPS) {
    const placement = placeGroups(model, groups, { ...options, groupGap });
    const routing = routeWires(model, placement, (table) => shownColumns(table, options.allColumns));
    if (!best || routing.overlaps < best.overlaps) best = { ...routing, placement };
    if (best.overlaps === 0) break;
  }
  return best!;
}

function lowest(values: number[]): number {
  return values.reduce((low, value) => Math.min(low, value), Infinity);
}

function roundedPath(points: [number, number][]): string {
  const [first, ...rest] = points;
  const last = rest.pop();
  if (!first || !last) return "";
  let path = `M${first[0]} ${first[1]}`;
  rest.forEach((corner, i) => {
    const before = points[i]!;
    const after = points[i + 2]!;
    const [inX, inY] = towards(corner, before);
    const [outX, outY] = towards(corner, after);
    path += `L${inX} ${inY}Q${corner[0]} ${corner[1]} ${outX} ${outY}`;
  });
  return `${path}L${last[0]} ${last[1]}`;
}

function towards([x, y]: [number, number], [toX, toY]: [number, number]): [number, number] {
  const length = Math.hypot(toX - x, toY - y);
  const share = length ? Math.min(CORNER, length / 2) / length : 0;
  return [x + (toX - x) * share, y + (toY - y) * share];
}
