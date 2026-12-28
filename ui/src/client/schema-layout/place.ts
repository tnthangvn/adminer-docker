import { type TableGroup, UNLINKED_GROUP } from "@/client/schema-layout/groups";
import type { SchemaColumn, SchemaModel, TableNode } from "@/client/schema-layout/model";

export const ROW_HEIGHT = 20;
export const HEAD_HEIGHT = 36;
export const ROWS_PADDING = 2;
export const HEAD_PORT = 18;
export const GROUP_PADDING = 26;
export const CARD_GAP = 40;
export const GUTTER = 96;

export const BAND = 80;
const GROUP_BOTTOM = 30;
const MIN_ROWS = 3;
const STAGGER = 5;
const RATIOS = [0.6, 0.85, 1.15, 1.6, 2.2];
const DISTANCE_WEIGHT = 0.3;

export type PlacedCard = { name: string; group: string; column: number; y: number; height: number };
export type PlacedGroup = {
  key: string;
  name: string | null;
  count: number;
  column: number;
  columns: number;
  y: number;
  height: number;
};
export type Placement = {
  cardWidth: number;
  groupGap: number;
  gutterRoom?: number[];
  columns: number;
  cards: PlacedCard[];
  groups: PlacedGroup[];
};

export type RowsOf = (table: TableNode) => SchemaColumn[];

type Stack = {
  group: TableGroup;
  columns: number;
  height: number;
  cards: { name: string; column: number; y: number }[];
};
type Spot = { box: Stack; column: number; y: number };

export function shownColumns(table: TableNode, allColumns: boolean) {
  if (allColumns) return table.columns;
  const keyColumns = new Set([
    ...table.foreignKeys.flatMap((key) => key.columns),
    ...table.incoming.flatMap((link) => link.key.referencedColumns),
  ]);
  return table.columns.filter((column) => column.primaryKey || keyColumns.has(column.name));
}

export function cardHeights(model: SchemaModel, rowsOf: RowsOf): Map<string, number> {
  return new Map(
    [...model.tables.values()].map((table) => {
      const rows = rowsOf(table).length;
      const more = rows < table.columns.length ? 1 : 0;
      return [table.name, HEAD_HEIGHT + ROWS_PADDING * 2 + ROW_HEIGHT * Math.max(MIN_ROWS, rows + more)];
    }),
  );
}

export function placeGroups(
  model: SchemaModel,
  groups: TableGroup[],
  { allColumns, aspect, groupGap }: { allColumns: boolean; aspect: number; groupGap: number },
): Placement {
  const cardWidth = allColumns ? 300 : 256;
  const pitch = cardWidth + GUTTER;
  const heights = cardHeights(model, (table) => shownColumns(table, allColumns));

  const linked = groups.filter((group) => group.key !== UNLINKED_GROUP);
  const unlinked = groups.find((group) => group.key === UNLINKED_GROUP);
  const ties = countTies(model, linked);
  let best: { scale: number; columns: number; spots: Spot[] } | null = null;

  for (const ratio of linked.length ? RATIOS : [1]) {
    const boxes = linked
      .map((group) => stack(group, columnsFor(group, heights, ratio, pitch), heights))
      .sort((a, b) => b.height - a.height || b.columns - a.columns);
    const widest = Math.max(1, ...boxes.map((box) => box.columns));
    const area = boxes.reduce((sum, box) => sum + box.columns * (box.height + groupGap), 0);
    const loose = (unlinked?.tables ?? []).reduce((sum, name) => sum + heights.get(name)! + CARD_GAP, 0);
    const ideal = Math.sqrt(((area + loose) * aspect) / pitch);
    for (let columns = widest; columns <= Math.max(widest, Math.ceil(ideal * 1.6)); columns += 1) {
      const spots = pack(boxes, columns, ties, groupGap);
      let used = Math.max(0, ...spots.map((spot) => spot.column + spot.box.columns));
      const bottom = Math.max(0, ...spots.map((spot) => spot.y + spot.box.height + groupGap));
      if (unlinked) {
        const box = stack(unlinked, Math.min(unlinked.tables.length, linked.length ? used : columns), heights);
        spots.push({ box, column: 0, y: bottom });
        used = Math.max(used, box.columns);
      }
      const height = Math.max(...spots.map((spot) => spot.y + spot.box.height));
      const scale = Math.min(aspect / (used * pitch), 1 / height);
      if (!best || scale > best.scale * 1.0001) best = { scale, columns: used, spots };
    }
  }

  const cards: PlacedCard[] = [];
  const placed: PlacedGroup[] = [];
  for (const { box, column, y } of best?.spots ?? []) {
    const { key, name, tables } = box.group;
    placed.push({ key, name, count: tables.length, column, columns: box.columns, y, height: box.height });
    for (const card of box.cards) {
      const at = column + card.column;
      cards.push({
        name: card.name,
        group: key,
        column: at,
        y: y + BAND + card.y + (key === UNLINKED_GROUP ? 0 : (at % 2) * STAGGER),
        height: heights.get(card.name)!,
      });
    }
  }
  return { cardWidth, groupGap, columns: best?.columns ?? 0, cards, groups: placed };
}

function columnsFor(group: TableGroup, heights: Map<string, number>, ratio: number, pitch: number): number {
  const total = group.tables.reduce((sum, name) => sum + heights.get(name)! + CARD_GAP, 0);
  return Math.min(group.tables.length, Math.max(2, Math.round(Math.sqrt((total * ratio) / pitch))));
}

export function stack(group: TableGroup, columns: number, heights: Map<string, number>): Stack {
  const bottoms = Array<number>(columns).fill(0);
  const cards = group.tables.map((name) => {
    const y = Math.min(...bottoms);
    const column = bottoms.indexOf(y);
    bottoms[column] = y + heights.get(name)! + CARD_GAP;
    return { name, column, y };
  });
  return { group, columns, cards, height: BAND + Math.max(...bottoms) - CARD_GAP + GROUP_BOTTOM };
}

function countTies(model: SchemaModel, groups: TableGroup[]): Map<string, Map<string, number>> {
  const groupOf = new Map(groups.flatMap((group) => group.tables.map((name) => [name, group.key] as const)));
  const ties = new Map<string, Map<string, number>>(groups.map((group) => [group.key, new Map()]));
  for (const link of model.links) {
    const from = groupOf.get(link.from);
    const to = groupOf.get(link.to);
    if (from === undefined || to === undefined || from === to || link.toSharedTable) continue;
    ties.get(from)!.set(to, (ties.get(from)!.get(to) ?? 0) + 1);
    ties.get(to)!.set(from, (ties.get(to)!.get(from) ?? 0) + 1);
  }
  return ties;
}

function pack(boxes: Stack[], columns: number, ties: Map<string, Map<string, number>>, groupGap: number): Spot[] {
  const skyline = Array<number>(columns).fill(0);
  const pitch = 300;
  const spots = new Map<string, Spot>();
  for (const box of boxes) {
    const related = [...ties.get(box.group.key)!].flatMap(([key, count]) => {
      const spot = spots.get(key);
      return spot ? [{ spot, count }] : [];
    });
    const weight = related.reduce((sum, { count }) => sum + count, 0);
    let best: { score: number; column: number; y: number } | null = null;
    for (let column = 0; column + box.columns <= columns; column += 1) {
      const y = Math.max(...skyline.slice(column, column + box.columns));
      const distance = related.reduce(
        (sum, { spot, count }) =>
          sum +
          count *
            (Math.abs(spot.column + spot.box.columns / 2 - column - box.columns / 2) * pitch +
              Math.abs(spot.y + spot.box.height / 2 - y - box.height / 2)),
        0,
      );
      const score = y + (weight ? (DISTANCE_WEIGHT * distance) / weight : 0);
      if (!best || score < best.score) best = { score, column, y };
    }
    const { column, y } = best!;
    spots.set(box.group.key, { box, column, y });
    skyline.fill(y + box.height + groupGap, column, column + box.columns);
  }
  return [...spots.values()];
}
