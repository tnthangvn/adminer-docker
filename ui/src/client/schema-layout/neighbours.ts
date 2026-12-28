import { type SchemaLayout, settleLayout } from "@/client/schema-layout/layout";
import { compareNames, type SchemaLink, type SchemaModel, type TableNode } from "@/client/schema-layout/model";
import {
  BAND,
  CARD_GAP,
  cardHeights,
  GUTTER,
  HEAD_HEIGHT,
  type PlacedCard,
  type PlacedGroup,
  type Placement,
  type RowsOf,
  shownColumns,
  stack,
} from "@/client/schema-layout/place";
import { routeWires } from "@/client/schema-layout/route";

export const POINTS_HERE = "in";
export const MIDDLE = "self";
export const POINTED_AT = "out";

const MOST_COLUMNS = 6;
const LINE_GAP = 5;
const PORT_GAP = LINE_GAP;
const ROOM_FOR_MARKS = 56;

export type Neighbourhood = { model: SchemaModel; layout: SchemaLayout; pointsHere: string[]; pointedAt: string[] };
type Options = { allColumns: boolean; aspect: number };

export function neighbourTables(model: SchemaModel, name: string): { pointsHere: string[]; pointedAt: string[] } {
  const { incoming, outgoing } = model.tables.get(name)!;
  const others = (names: string[]) => [...new Set(names)].filter((other) => other !== name);
  return {
    pointsHere: others(incoming.map((link) => link.from)).sort(compareNames),
    pointedAt: others(rowOrder(model.tables.get(name)!, outgoing).map((link) => link.to)),
  };
}

function rowOrder(table: TableNode, links: SchemaLink[]): SchemaLink[] {
  const row = new Map(table.columns.map((column, i) => [column.name, i]));
  return links.toSorted((a, b) => (row.get(a.columns[0]!) ?? 0) - (row.get(b.columns[0]!) ?? 0));
}

export function neighbourModel(model: SchemaModel, name: string): SchemaModel {
  const middle = model.tables.get(name)!;
  const links = [...new Set([...middle.incoming, ...middle.outgoing])];
  const { pointsHere, pointedAt } = neighbourTables(model, name);
  const tables = new Map<string, TableNode>([[name, middle]]);
  for (const other of [...pointsHere, ...pointedAt]) {
    const table = model.tables.get(other)!;
    const outgoing = links.filter((link) => link.from === other);
    tables.set(other, {
      ...table,
      outgoing,
      incoming: links.filter((link) => link.to === other),
      foreignKeys: outgoing.map((link) => link.key),
      outside: [],
    });
  }
  return { tables, links };
}

export function layoutNeighbours(whole: SchemaModel, name: string, options: Options): Neighbourhood {
  const model = neighbourModel(whole, name);
  const { pointsHere, pointedAt } = neighbourTables(whole, name);
  const left = pointsHere;
  const right = pointedAt.filter((other) => !left.includes(other));
  const rowsOf: RowsOf = (table) => shownColumns(table, options.allColumns && table.name === name);
  const placement = placeAround(model, name, left, right, rowsOf, options);
  const routing = routeWires(model, placement, rowsOf, true);
  return { model, layout: settleLayout(placement, routing, LINE_GAP), pointsHere, pointedAt };
}

function placeAround(
  model: SchemaModel,
  name: string,
  left: string[],
  right: string[],
  rowsOf: RowsOf,
  { allColumns, aspect }: Options,
): Placement {
  const cardWidth = allColumns ? 300 : 256;
  const heights = cardHeights(model, rowsOf);
  const lines = model.tables.get(name)!.incoming.length;
  heights.set(name, Math.max(heights.get(name)!, lines * PORT_GAP + HEAD_HEIGHT));
  const side = (key: string, tables: string[], columns: number) => stack({ key, name: null, tables }, columns, heights);
  const middle = side(MIDDLE, [name], 1);
  const widths = (count: number) =>
    count ? Array.from({ length: Math.min(count, MOST_COLUMNS) }, (_, i) => i + 1) : [0];

  let best: { scale: number; before: number; after: number } | null = null;
  for (const before of widths(left.length)) {
    for (const after of widths(right.length)) {
      const height = Math.max(
        middle.height,
        before ? side(POINTS_HERE, left, before).height : 0,
        after ? side(POINTED_AT, right, after).height : 0,
      );
      const width = (before + 1 + after) * (cardWidth + GUTTER) + (left.length + right.length) * LINE_GAP;
      const scale = Math.min(aspect / width, 1 / height);
      if (!best || scale > best.scale * 1.02) best = { scale, before, after };
    }
  }
  const { before, after } = best!;
  const columns = before + 1 + after;

  const parts = [
    ...(before ? [{ key: POINTS_HERE, column: 0, box: side(POINTS_HERE, left, before) }] : []),
    { key: MIDDLE, column: before, box: middle },
    ...(after ? [{ key: POINTED_AT, column: before + 1, box: side(POINTED_AT, right, after) }] : []),
  ];
  const tallest = Math.max(...parts.map(({ box }) => box.height));
  const cards: PlacedCard[] = [];
  const groups: PlacedGroup[] = [];
  for (const { key, column, box } of parts) {
    const y = (tallest - box.height) / 2;
    const { tables } = box.group;
    groups.push({ key, name: null, count: tables.length, column, columns: box.columns, y, height: box.height });
    for (const card of box.cards) {
      cards.push({
        name: card.name,
        group: key,
        column: column + card.column,
        y: y + BAND + card.y,
        height: heights.get(card.name)!,
      });
    }
  }
  return {
    cardWidth,
    groupGap: CARD_GAP * 2,
    columns,
    cards,
    groups,
    gutterRoom: gutterRoom(model, name, cards, columns),
  };
}

function gutterRoom(model: SchemaModel, name: string, cards: PlacedCard[], columns: number): number[] {
  const columnOf = new Map(cards.map((card) => [card.name, card.column]));
  const middle = columnOf.get(name)!;
  const passing = Array<number>(columns + 1).fill(0);
  for (const { from, to } of model.links) {
    const other = columnOf.get(from === name ? to : from)!;
    const [first, last] = other < middle ? [other + 1, middle] : [middle + 1, Math.max(other, middle + 1)];
    for (let gutter = first; gutter <= last; gutter += 1) passing[gutter]! += 1;
  }
  return passing.map((count) => ROOM_FOR_MARKS + count * LINE_GAP);
}
