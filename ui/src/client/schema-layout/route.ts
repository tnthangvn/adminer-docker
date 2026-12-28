import { compareNames, type SchemaLink, type SchemaModel } from "@/client/schema-layout/model";
import {
  CARD_GAP,
  GROUP_PADDING,
  GUTTER,
  HEAD_HEIGHT,
  HEAD_PORT,
  type PlacedCard,
  type PlacedGroup,
  type Placement,
  ROW_HEIGHT,
  ROWS_PADDING,
  type RowsOf,
} from "@/client/schema-layout/place";

export type Side = -1 | 1;
export type WireEnd = { x: number; y: number; side: Side };
export type RoutedWire = { link: SchemaLink; points: [number, number][]; start: WireEnd; end: WireEnd };
export type Routing = { columnX: number[]; wires: RoutedWire[]; overlaps: number };

type Level = {
  column: number;
  y: number;
  low: number;
  high: number;
  group: string | null;
  capacity: number;
  uses: number;
};
type Crossing = { level: Level; run: Run };
type Run = { low: number; high: number; y: number; first: number; last: number; at: number };
type Child = { link: SchemaLink; card: PlacedCard; y: number };
type Route = { child: Child; side: Side; parentSide: Side; crossings: Crossing[] };
type Tree = { parent: PlacedCard; children: Child[]; shared: boolean; routes: Route[] };
type Segment = { tree: number; low: number; high: number; lean: number; lane: number };
type Grid = {
  offsets: number[];
  ys: number[];
  gutterOf: number[];
  right: (number | undefined)[];
  left: (number | undefined)[];
  rightLevel: (Level | undefined)[];
  leftLevel: (Level | undefined)[];
  inside: (string | null)[];
};

const TURN = 60;
const FOREIGN_GROUP = 1.6;
const CROWDED = 600;
const BUSY = 10;
const LANE = 8;
const WIDE_LANE = 12;
const END_MARK = 30;
const EDGE = 4;
const STRAIGHT_ENOUGH = 12;
const REACH = 70;

export function routeWires(model: SchemaModel, placement: Placement, rowsOf: RowsOf, apart = false): Routing {
  const grid = buildGrid(placement);
  const trees = buildTrees(model, placement, rowsOf);
  const search = createSearch(grid, placement.cardWidth + GUTTER);
  for (const tree of trees) {
    const parts = apart ? tree.children.map((child) => ({ ...tree, children: [child] })) : [tree];
    tree.routes = parts.flatMap((part) => search(part));
  }
  const overlaps = settleRuns(trees);
  const { columnX, laneX } = settleLanes(trees, placement);

  const wires = trees.flatMap((tree, index) =>
    tree.routes.map((route) => drawRoute(tree, route, placement.cardWidth, columnX, (g, y) => laneX(index, g, y))),
  );
  return { columnX, wires, overlaps };
}

function gutterAt(column: number, side: Side): number {
  return side < 0 ? column : column + 1;
}

function buildTrees(model: SchemaModel, placement: Placement, rowsOf: RowsOf): Tree[] {
  const cards = new Map(placement.cards.map((card) => [card.name, card]));
  const trees = new Map<string, Tree>();
  for (const link of model.links) {
    const table = model.tables.get(link.from)!;
    const card = cards.get(link.from)!;
    const row = rowsOf(table).findIndex((column) => column.name === link.columns[0]);
    const y = card.y + HEAD_HEIGHT + ROWS_PADDING + ROW_HEIGHT * (Math.max(0, row) + 0.5);
    const tree = trees.get(link.to) ?? {
      parent: cards.get(link.to)!,
      children: [],
      shared: link.toSharedTable,
      routes: [],
    };
    tree.children.push({ link, card, y });
    trees.set(link.to, tree);
  }
  return [...trees.values()].sort(
    (a, b) =>
      Number(a.shared) - Number(b.shared) ||
      a.children.length - b.children.length ||
      compareNames(a.parent.name, b.parent.name),
  );
}

function buildGrid({ columns, groupGap, cards, groups }: Placement): Grid {
  const own = Array.from({ length: columns }, (_, column) => columnLevels(column, groupGap, cards, groups));
  const levels = own.map((list, column) => {
    const outside = list.filter((level) => level.group === null);
    const borrowed = [column - 1, column + 1]
      .flatMap((other) => own[other] ?? [])
      .filter((level) => level.group === null)
      .flatMap(({ y }) => {
        const zone = outside.find((level) => level.low <= y && y <= level.high);
        return zone ? [makeLevel(column, y, zone.low, zone.high, null)] : [];
      });
    const byY = new Map<number, Level>();
    for (const level of [...list, ...borrowed]) if (!byY.has(level.y)) byY.set(level.y, level);
    return byY;
  });

  const grid: Grid = {
    offsets: [0],
    ys: [],
    gutterOf: [],
    right: [],
    left: [],
    rightLevel: [],
    leftLevel: [],
    inside: [],
  };
  const nodeAt: Map<number, number>[] = [];
  for (let gutter = 0; gutter <= columns; gutter += 1) {
    const before = levels[gutter - 1];
    const after = levels[gutter];
    const ys = [...new Set([...(before?.keys() ?? []), ...(after?.keys() ?? [])])].sort((a, b) => a - b);
    const spanning = groups.filter((group) => group.column < gutter && gutter < group.column + group.columns);
    const nodes = new Map<number, number>();
    ys.forEach((y, i) => {
      const node = grid.ys.length;
      const middle = (y + (ys[i + 1] ?? y)) / 2;
      nodes.set(y, node);
      grid.ys.push(y);
      grid.gutterOf.push(gutter);
      grid.rightLevel.push(after?.get(y));
      grid.leftLevel.push(before?.get(y));
      grid.inside.push(spanning.find((group) => group.y < middle && middle < group.y + group.height)?.key ?? null);
    });
    nodeAt.push(nodes);
    grid.offsets.push(grid.ys.length);
  }
  grid.ys.forEach((y, node) => {
    const gutter = grid.gutterOf[node]!;
    grid.right.push(grid.rightLevel[node] && nodeAt[gutter + 1]!.get(y));
    grid.left.push(grid.leftLevel[node] && nodeAt[gutter - 1]!.get(y));
  });
  return grid;
}

function columnLevels(column: number, groupGap: number, cards: PlacedCard[], groups: PlacedGroup[]): Level[] {
  const levels: Level[] = [];
  const crossed = groups
    .filter((group) => group.column <= column && column < group.column + group.columns)
    .sort((a, b) => a.y - b.y);
  let top = -Infinity;
  const addOutside = (low: number, high: number) => {
    const half = groupGap / 2;
    if (high === Infinity) levels.push(makeLevel(column, low + half, low + EDGE, low + groupGap * 3, null));
    else if (low === -Infinity) levels.push(makeLevel(column, high - half, high - groupGap * 3, high - EDGE, null));
    else {
      levels.push(makeLevel(column, low + half, low + EDGE, high - EDGE, null));
      if (high - half > low + half) levels.push(makeLevel(column, high - half, low + EDGE, high - EDGE, null));
    }
  };
  for (const group of crossed) {
    addOutside(top, group.y);
    top = group.y + group.height;
    const stack = cards.filter((card) => card.group === group.key && card.column === column).sort((a, b) => a.y - b.y);
    stack.forEach((card, i) => {
      const bottom = card.y + card.height;
      if (stack[i + 1]) {
        levels.push(makeLevel(column, bottom + CARD_GAP / 2, bottom + EDGE, bottom + CARD_GAP - EDGE, group.key));
      } else if (top - bottom > CARD_GAP + GROUP_PADDING) {
        levels.push(makeLevel(column, bottom + CARD_GAP / 2, bottom + EDGE, top - EDGE, group.key));
      }
    });
  }
  addOutside(top, Infinity);
  return levels;
}

function makeLevel(column: number, y: number, low: number, high: number, group: string | null): Level {
  const reach = Math.min(high, y + REACH) - Math.max(low, y - REACH);
  return { column, y, low, high, group, capacity: Math.floor(reach / 5), uses: 0 };
}

function createSearch(grid: Grid, pitch: number): (tree: Tree) => Route[] {
  const states = grid.ys.length * 2;
  const distance = new Float64Array(states).fill(Infinity);
  const previous = new Int32Array(states);
  const touched: number[] = [];
  const heap = createHeap();

  const relax = (state: number, value: number, from: number) => {
    if (value >= distance[state]! - 1e-9) return;
    if (distance[state] === Infinity) touched.push(state);
    distance[state] = value;
    previous[state] = from;
    heap.push(value, state);
  };

  const around = (gutter: number, y: number): number[] => {
    let low = grid.offsets[gutter]!;
    const end = grid.offsets[gutter + 1]!;
    let high = end;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (grid.ys[middle]! < y) low = middle + 1;
      else high = middle;
    }
    return [low - 1, low].filter((node) => node >= grid.offsets[gutter]! && node < end);
  };

  return (tree) => {
    for (const state of touched) distance[state] = Infinity;
    touched.length = 0;
    heap.clear();

    const portY = tree.parent.y + HEAD_PORT;
    const home = tree.parent.group;
    const sides = [-1, 1] as const;
    const crossCost = (level: Level) =>
      pitch * (level.group !== null && level.group !== home ? FOREIGN_GROUP : 1) +
      (level.uses >= level.capacity ? CROWDED : level.uses * BUSY);

    sides.forEach((side, i) => {
      for (const node of around(gutterAt(tree.parent.column, side), portY)) {
        relax(node * 2 + 1, Math.abs(grid.ys[node]! - portY), -1 - i);
      }
    });

    const goals = new Map<number, { child: number; extra: number; side: Side }[]>();
    const best = tree.children.map(({ card, y }, child) => {
      let found: { cost: number; side: Side; state: number } = { cost: Infinity, side: 1, state: -1 };
      for (const side of sides) {
        const gutter = gutterAt(card.column, side);
        sides.forEach((parentSide, i) => {
          const cost = Math.abs(y - portY);
          if (gutterAt(tree.parent.column, parentSide) === gutter && cost < found.cost) {
            found = { cost, side, state: -1 - i };
          }
        });
        for (const node of around(gutter, y)) {
          const extra = Math.abs(grid.ys[node]! - y);
          for (const vertical of [0, 1]) {
            const state = node * 2 + vertical;
            const goal = { child, side, extra: extra + (vertical ? 0 : TURN) };
            goals.set(state, [...(goals.get(state) ?? []), goal]);
          }
        }
      }
      return found;
    });

    let limit = Math.max(...best.map(({ cost }) => cost));
    while (heap.size()) {
      const [value, state] = heap.pop();
      if (value > limit) break;
      if (value > distance[state]!) continue;
      const reached = goals.get(state);
      if (reached) {
        for (const { child, side, extra } of reached) {
          if (value + extra < best[child]!.cost) best[child] = { cost: value + extra, side, state };
        }
        limit = Math.max(...best.map(({ cost }) => cost));
      }
      const node = state >> 1;
      const vertical = state & 1;
      const across = vertical ? TURN : 0;
      const along = vertical ? 0 : TURN;
      const right = grid.right[node];
      const left = grid.left[node];
      if (right !== undefined) relax(right * 2, value + across + crossCost(grid.rightLevel[node]!), state);
      if (left !== undefined) relax(left * 2, value + across + crossCost(grid.leftLevel[node]!), state);
      for (const next of [node - 1, node + 1]) {
        if (grid.gutterOf[next] !== grid.gutterOf[node]) continue;
        const inside = grid.inside[Math.min(node, next)];
        const length = Math.abs(grid.ys[next]! - grid.ys[node]!);
        relax(next * 2 + 1, value + along + length * (inside && inside !== home ? FOREIGN_GROUP : 1), state);
      }
    }

    const crossings = new Map<Level, Crossing>();
    return tree.children.map((child, i) => {
      const path: Crossing[] = [];
      let { state } = best[i]!;
      while (state >= 0) {
        const from = previous[state]!;
        if (from >= 0 && grid.gutterOf[from >> 1] !== grid.gutterOf[state >> 1]) {
          const goesLeft = grid.gutterOf[from >> 1]! < grid.gutterOf[state >> 1]!;
          const level = (goesLeft ? grid.leftLevel : grid.rightLevel)[state >> 1]!;
          let crossing = crossings.get(level);
          if (!crossing) {
            level.uses += 1;
            const { y, low, high, column } = level;
            crossing = { level, run: { low, high, y, first: column, last: column, at: y } };
            crossings.set(level, crossing);
          }
          path.push(crossing);
        }
        state = from;
      }
      return { child, side: best[i]!.side, parentSide: sides[-1 - state]!, crossings: path };
    });
  };
}

function createHeap() {
  const values: number[] = [];
  const states: number[] = [];
  const swap = (a: number, b: number) => {
    [values[a], values[b]] = [values[b]!, values[a]!];
    [states[a], states[b]] = [states[b]!, states[a]!];
  };
  return {
    size: () => values.length,
    clear: () => {
      values.length = 0;
      states.length = 0;
    },
    push: (value: number, state: number) => {
      let i = values.push(value) - 1;
      states.push(state);
      while (i > 0) {
        const parent = (i - 1) >> 1;
        if (values[parent]! <= values[i]!) break;
        swap(i, parent);
        i = parent;
      }
    },
    pop: (): [number, number] => {
      swap(0, values.length - 1);
      const top: [number, number] = [values.pop()!, states.pop()!];
      for (let i = 0; ;) {
        let smallest = i;
        for (const child of [2 * i + 1, 2 * i + 2]) {
          if (child < values.length && values[child]! < values[smallest]!) smallest = child;
        }
        if (smallest === i) return top;
        swap(i, smallest);
        i = smallest;
      }
    },
  };
}

function settleRuns(trees: Tree[]): number {
  const taken = new Map<string, number>();
  let overlaps = 0;
  trees.forEach((tree, index) => {
    const joined = new Map<Run, Run>();
    const rootOf = (run: Run): Run => {
      const next = joined.get(run);
      return next ? rootOf(next) : run;
    };
    for (const { crossings } of tree.routes) {
      crossings.forEach((crossing, i) => {
        const before = crossings[i - 1];
        if (!before) return;
        const a = rootOf(before.run);
        const b = rootOf(crossing.run);
        const low = Math.max(a.low, b.low);
        const high = Math.min(a.high, b.high);
        const apart = a.last < b.first || b.last < a.first;
        const near = Math.abs(a.y - b.y) <= CARD_GAP;
        if (a === b || !apart || !near || high - low < STRAIGHT_ENOUGH) return;
        Object.assign(a, { low, high, first: Math.min(a.first, b.first), last: Math.max(a.last, b.last) });
        joined.set(b, a);
      });
    }
    const runs = new Set<Run>();
    for (const { crossings } of tree.routes) {
      for (const crossing of crossings) runs.add((crossing.run = rootOf(crossing.run)));
    }
    for (const run of runs) {
      const spots: string[] = [];
      for (let column = run.first; column <= run.last; column += 1) spots.push(`c${column}`);
      for (let gutter = run.first; gutter <= run.last + 1; gutter += 1) spots.push(`g${gutter}`);
      const conflicts = (y: number) => spots.filter((spot) => (taken.get(`${spot}:${y}`) ?? index) !== index).length;
      run.at = pickLane(run, conflicts);
      if (conflicts(run.at)) overlaps += 1;
      for (const spot of spots) taken.set(`${spot}:${run.at}`, index);
    }
  });
  return overlaps;
}

function pickLane({ low, high, y }: Run, conflicts: (y: number) => number): number {
  const centre = Math.min(high, Math.max(low, y));
  let best = { y: centre, score: Infinity };
  for (const [step, shift, penalty] of [
    [10, 0.5, 0],
    [10, 5.5, 20],
  ] as const) {
    for (let at = Math.ceil((low - shift) / step) * step + shift; at <= high; at += step) {
      const score = conflicts(at) * 10_000 + Math.abs(at - centre) + penalty;
      if (score < best.score) best = { y: at, score };
    }
  }
  return best.y;
}

function verticals(tree: Tree, { child, side, parentSide, crossings }: Route) {
  const legs: { gutter: number; from: number; to: number; fromLean: number; toLean: number }[] = [];
  let gutter = gutterAt(child.card.column, side);
  let y = child.y;
  let lean: number = side;
  for (const { level, run } of crossings) {
    const goesRight = level.column === gutter;
    legs.push({ gutter, from: y, to: run.at, fromLean: lean, toLean: goesRight ? -1 : 1 });
    gutter = goesRight ? gutter + 1 : gutter - 1;
    lean = goesRight ? 1 : -1;
    y = run.at;
  }
  legs.push({ gutter, from: y, to: tree.parent.y + HEAD_PORT, fromLean: lean, toLean: parentSide });
  return legs;
}

function settleLanes(trees: Tree[], { columns, cardWidth, gutterRoom }: Placement) {
  const gutters = Array.from({ length: columns + 1 }, () => new Map<number, Segment[]>());
  trees.forEach((tree, index) => {
    for (const route of tree.routes) {
      for (const leg of verticals(tree, route)) {
        if (leg.from === leg.to) continue;
        const own = gutters[leg.gutter]!.get(index) ?? [];
        own.push({
          tree: index,
          low: Math.min(leg.from, leg.to),
          high: Math.max(leg.from, leg.to),
          lean: leg.fromLean + leg.toLean,
          lane: 0,
        });
        gutters[leg.gutter]!.set(index, own);
      }
    }
  });

  const columnX: number[] = [];
  const laneCentres: ((lane: number) => number)[] = [];
  let x = 0;
  gutters.forEach((byTree, gutter) => {
    const segments: Segment[] = [];
    for (const [tree, own] of byTree) {
      const merged = mergeSegments(own);
      byTree.set(tree, merged);
      segments.push(...merged);
    }
    const lanes = assignLanes(segments);
    const spacing = lanes <= 4 ? WIDE_LANE : LANE;
    const width = Math.max(GUTTER, END_MARK * 2 + (lanes - 1) * spacing, gutterRoom?.[gutter] ?? 0);
    const first = x + width / 2 - ((lanes - 1) * spacing) / 2;
    laneCentres.push((lane) => first + lane * spacing);
    x += width;
    if (gutter < columns) {
      columnX.push(x);
      x += cardWidth;
    }
  });

  const laneX = (tree: number, gutter: number, y: number) => {
    const segment = gutters[gutter]!.get(tree)!.find(({ low, high }) => low <= y && y <= high)!;
    return laneCentres[gutter]!(segment.lane);
  };
  return { columnX, laneX };
}

function mergeSegments(own: Segment[]): Segment[] {
  own.sort((a, b) => a.low - b.low);
  const merged: Segment[] = [];
  for (const segment of own) {
    const last = merged.at(-1);
    if (last && segment.low <= last.high) {
      last.high = Math.max(last.high, segment.high);
      last.lean += segment.lean;
    } else merged.push(segment);
  }
  return merged;
}

function assignLanes(segments: Segment[]): number {
  segments.sort((a, b) => a.low - b.low || a.high - b.high || a.tree - b.tree);
  const active = new Set<Segment>();
  const sweep = (visit: (segment: Segment) => void) => {
    active.clear();
    for (const segment of segments) {
      for (const other of active) if (other.high + LANE <= segment.low) active.delete(other);
      visit(segment);
      active.add(segment);
    }
  };
  let lanes = 1;
  sweep(() => (lanes = Math.max(lanes, active.size + 1)));
  sweep((segment) => {
    const used = new Set([...active].map((other) => other.lane));
    const free = Array.from({ length: lanes }, (_, lane) => lane).filter((lane) => !used.has(lane));
    if (segment.lean < 0) segment.lane = free.at(-1)!;
    else if (segment.lean > 0) segment.lane = free[0]!;
    else segment.lane = free[Math.floor(free.length / 2)]!;
  });
  return lanes;
}

function drawRoute(
  tree: Tree,
  route: Route,
  cardWidth: number,
  columnX: number[],
  laneX: (gutter: number, y: number) => number,
): RoutedWire {
  const { child, side, parentSide } = route;
  const edge = (card: PlacedCard, at: Side) => columnX[card.column]! + (at < 0 ? 0 : cardWidth);
  const start: WireEnd = { x: edge(child.card, side), y: child.y, side };
  const end: WireEnd = { x: edge(tree.parent, parentSide), y: tree.parent.y + HEAD_PORT, side: parentSide };
  const points: [number, number][] = [[start.x, start.y]];
  for (const { gutter, from, to } of verticals(tree, route)) {
    if (from === to) continue;
    const x = laneX(gutter, from);
    points.push([x, from], [x, to]);
  }
  points.push([end.x, end.y]);
  return { link: child.link, points, start, end };
}
