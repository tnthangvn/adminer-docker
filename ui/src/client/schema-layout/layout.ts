import type { TableGroup } from "@/client/schema-layout/groups";
import type { SchemaModel } from "@/client/schema-layout/model";
import {
  GROUP_PADDING,
  type PlacedCard,
  type PlacedGroup,
  placeGroups,
  type Placement,
} from "@/client/schema-layout/place";
import { type RoutedWire, type Routing, routeWires } from "@/client/schema-layout/route";

export type Box = { x: number; y: number; width: number; height: number };
export type SchemaCard = Box & Pick<PlacedCard, "name" | "group">;
export type SchemaGroupBox = Box & Pick<PlacedGroup, "key" | "name" | "count">;
export type SchemaWire = RoutedWire & { path: string };
export type SchemaLayout = {
  width: number;
  height: number;
  cards: Map<string, SchemaCard>;
  groups: SchemaGroupBox[];
  wires: SchemaWire[];
};

const MARGIN = 10;
const CORNER = 7;
const GROUP_GAPS = [70, 130, 210];

export function layoutSchema(
  model: SchemaModel,
  groups: TableGroup[],
  options: { allColumns: boolean; aspect: number },
): SchemaLayout {
  const { placement, columnX, wires } = arrangeWithRoom(model, groups, options);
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

  return {
    width: boxes.length ? -lowest(xs.map((x) => -x)) + MARGIN - left : 0,
    height: boxes.length ? -lowest(ys.map((y) => -y)) + MARGIN - top : 0,
    cards: new Map(
      placement.cards.map(({ name, group, column, y, height }) => [
        name,
        { name, group, x: columnX[column]! - left, y: y - top, width: cardWidth, height },
      ]),
    ),
    groups: boxes.map((box) => ({ ...box, x: box.x - left, y: box.y - top })),
    wires: wires.map((wire) => {
      const points = wire.points.map(([x, y]): [number, number] => [x - left, y - top]);
      return {
        link: wire.link,
        points,
        start: { ...wire.start, x: wire.start.x - left, y: wire.start.y - top },
        end: { ...wire.end, x: wire.end.x - left, y: wire.end.y - top },
        path: roundedPath(points),
      };
    }),
  };
}

function arrangeWithRoom(
  model: SchemaModel,
  groups: TableGroup[],
  options: { allColumns: boolean; aspect: number },
): Routing & { placement: Placement } {
  let best: (Routing & { placement: Placement }) | null = null;
  for (const groupGap of GROUP_GAPS) {
    const placement = placeGroups(model, groups, { ...options, groupGap });
    const routing = routeWires(model, placement, options.allColumns);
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
