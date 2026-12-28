import type { SchemaLink, SchemaModel } from "@/client/schema-layout/model";
import type { RoutedWire } from "@/client/schema-layout/route";

export const LINE_COLOURS = 12;

type Colours = Map<string, number>;
type End = { knot: string; table: string; place: number };
type Knot = (SchemaLink | undefined)[];

const NEAR = 14;
const LONG_ENOUGH = 24;
const BESIDE = 100;
const REPEATED = 40;
const ROUNDS = 3;
const ALIKE = [0, 30, 10];
const CLOSE_BY = 3;
const AROUND_THE_WHEEL = [0, 6, 2, 9, 4, 7, 1, 11, 5, 3, 8, 10];
const WHEEL_PLACE = AROUND_THE_WHEEL.map((_, colour) => AROUND_THE_WHEEL.indexOf(colour));

export function colourLinks(model: SchemaModel, wires: readonly RoutedWire[]): Colours {
  const beside = sideBySide(wires);
  const around = new Map<string, SchemaLink[]>();
  const endsOf = new Map<string, End[]>(model.links.map((link) => [link.id, []]));
  for (const table of model.tables.values()) {
    const links = [...table.incoming, ...table.outgoing.filter((link) => link.to !== table.name)];
    around.set(table.name, links);
    links.forEach((link, place) => {
      const knot = JSON.stringify([table.name, Math.floor(place / LINE_COLOURS)]);
      endsOf.get(link.id)!.push({ knot, table: table.name, place });
    });
  }

  const colours: Colours = new Map();
  const knots = new Map<string, Knot>();
  const knotAt = (key: string) => {
    let knot = knots.get(key);
    if (!knot) knots.set(key, (knot = Array<SchemaLink | undefined>(LINE_COLOURS).fill(undefined)));
    return knot;
  };
  const paint = (link: SchemaLink, colour: number) => {
    colours.set(link.id, colour);
    for (const { knot } of endsOf.get(link.id)!) knotAt(knot)[colour] = link;
  };
  const wipe = (link: SchemaLink) => {
    const colour = colours.get(link.id);
    if (colour === undefined) return;
    colours.delete(link.id);
    for (const { knot } of endsOf.get(link.id)!) {
      if (knotAt(knot)[colour] === link) knotAt(knot)[colour] = undefined;
    }
  };

  const costs = (link: SchemaLink) => {
    const cost = Array.from({ length: LINE_COLOURS }, (_, colour) => colour * 0.01);
    for (const [other, weight] of beside.get(link.id) ?? []) {
      const colour = colours.get(other);
      if (colour !== undefined) cost[colour]! += weight;
    }
    for (const { table, place } of endsOf.get(link.id)!) {
      const links = around.get(table)!;
      const from = Math.max(0, place - LINE_COLOURS);
      links.slice(from, place + LINE_COLOURS).forEach((other, i) => {
        const colour = colours.get(other.id);
        if (other === link || colour === undefined) return;
        const away = Math.abs(from + i - place);
        if (links.length > LINE_COLOURS) cost[colour]! += REPEATED * (LINE_COLOURS - away);
        const share = away <= CLOSE_BY ? 1 : 1 / links.length;
        ALIKE.forEach((weight, step) => {
          for (const side of [-step, step]) {
            const place = (WHEEL_PLACE[colour]! + side + LINE_COLOURS) % LINE_COLOURS;
            cost[AROUND_THE_WHEEL[place]!]! += weight * share;
          }
        });
      });
    }
    return cost;
  };
  const freeAt = (link: SchemaLink) => {
    const ends = endsOf.get(link.id)!.map(({ knot }) => knotAt(knot));
    return Array.from({ length: LINE_COLOURS }, (_, colour) => colour).filter((colour) =>
      ends.every((knot) => knot[colour] === undefined),
    );
  };
  const cheapest = (cost: number[], allowed: number[]) =>
    allowed.reduce((best, colour) => (cost[colour]! < cost[best]! ? colour : best));

  const makeRoom = (link: SchemaLink): number | null => {
    const [near, far] = endsOf.get(link.id)!;
    if (!near || !far) return null;
    const open = (end: End) => knotAt(end.knot).flatMap((used, colour) => (used ? [] : [colour]));
    for (const a of open(near)) {
      for (const b of open(far)) {
        const chain: SchemaLink[] = [];
        let knot = far.knot;
        for (let colour = a; ; colour = colour === a ? b : a) {
          const next = knotAt(knot)[colour];
          if (!next) break;
          chain.push(next);
          const onward = endsOf.get(next.id)!.find((end) => end.knot !== knot);
          if (!onward) break;
          knot = onward.knot;
        }
        if (knot === near.knot) continue;
        const swapped = chain.map((other) => [other, colours.get(other.id) === a ? b : a] as const);
        for (const other of chain) wipe(other);
        for (const [other, colour] of swapped) paint(other, colour);
        return a;
      }
    }
    return null;
  };

  const busy = (link: SchemaLink) =>
    endsOf.get(link.id)!.reduce((sum, { table }) => sum + Math.min(LINE_COLOURS, around.get(table)!.length), 0);
  const all = Array.from({ length: LINE_COLOURS }, (_, colour) => colour);
  for (const link of model.links.toSorted((a, b) => busy(b) - busy(a))) {
    const free = freeAt(link);
    const colour = free.length ? cheapest(costs(link), free) : (makeRoom(link) ?? cheapest(costs(link), all));
    paint(link, colour);
  }
  for (let round = 0; round < ROUNDS; round += 1) {
    for (const link of model.links) {
      const before = colours.get(link.id)!;
      wipe(link);
      paint(link, cheapest(costs(link), [before, ...freeAt(link)]));
    }
  }
  return colours;
}

export function sideBySide(wires: readonly RoutedWire[]): Map<string, Map<string, number>> {
  const beside = new Map<string, Map<string, number>>();
  const add = (a: string, b: string, weight: number) => {
    const others = beside.get(a) ?? new Map<string, number>();
    others.set(b, (others.get(b) ?? 0) + weight);
    beside.set(a, others);
  };
  for (const axis of [0, 1] as const) {
    const along = axis ? 0 : 1;
    const pieces = wires.flatMap(({ link, points }) =>
      points.slice(1).flatMap((to, i) => {
        const from = points[i]!;
        if (from[axis] !== to[axis] || from[along] === to[along]) return [];
        const [low, high] = [Math.min(from[along], to[along]), Math.max(from[along], to[along])];
        return [{ id: link.id, at: from[axis], low, high }];
      }),
    );
    pieces.sort((a, b) => a.at - b.at);
    pieces.forEach((piece, i) => {
      for (let j = i + 1; j < pieces.length && pieces[j]!.at - piece.at <= NEAR; j += 1) {
        const other = pieces[j]!;
        const shared = Math.min(piece.high, other.high) - Math.max(piece.low, other.low);
        if (other.id === piece.id || shared < LONG_ENOUGH) continue;
        const weight = BESIDE * Math.min(3, shared / 100);
        add(piece.id, other.id, weight);
        add(other.id, piece.id, weight);
      }
    });
  }
  return beside;
}
