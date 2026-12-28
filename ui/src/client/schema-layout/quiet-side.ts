import type { RoutedWire } from "@/client/schema-layout/route";

type Point = { x: number; y: number };
type Frame = { left: number; top: number; right: number; bottom: number };

const PANEL = { width: 380, height: 320 };
const GAP = 14;
const EDGE = 8;
const CARD_PART = 120;
const SIDES = ["bottom", "right", "left", "top"] as const;

export type QuietSide = (typeof SIDES)[number];

const within = (low: number, high: number, from: number, to: number) =>
  Math.max(0, Math.min(high, to) - Math.max(low, from));

export function quietSide(
  lines: readonly Pick<RoutedWire, "points" | "start" | "end">[],
  at: Point,
  room: { width: number; height: number },
): QuietSide {
  const pieces = lines.flatMap(({ points, start, end }) => {
    const all = [[start.x - start.side * CARD_PART, start.y], ...points, [end.x - end.side * CARD_PART, end.y]] as [
      number,
      number,
    ][];
    return all.slice(1).map((to, i) => [all[i]!, to] as const);
  });
  const covered = ({ left, top, right, bottom }: Frame) =>
    pieces.reduce((sum, [[x1, y1], [x2, y2]]) => {
      if (Math.max(x1, x2) < left || Math.min(x1, x2) > right) return sum;
      if (Math.max(y1, y2) < top || Math.min(y1, y2) > bottom) return sum;
      return (
        sum +
        within(left, right, Math.min(x1, x2), Math.max(x1, x2)) +
        within(top, bottom, Math.min(y1, y2), Math.max(y1, y2))
      );
    }, 0);
  const inside = (start: number, size: number, total: number) => Math.max(EDGE, Math.min(start, total - EDGE - size));

  let best: { side: QuietSide; cost: number } = { side: "bottom", cost: Infinity };
  for (const side of SIDES) {
    const upright = side === "top" || side === "bottom";
    const left = upright
      ? inside(at.x, PANEL.width, room.width)
      : side === "right"
        ? at.x + GAP
        : at.x - GAP - PANEL.width;
    const top = upright
      ? side === "bottom"
        ? at.y + GAP
        : at.y - GAP - PANEL.height
      : inside(at.y, PANEL.height, room.height);
    const right = left + PANEL.width;
    const bottom = top + PANEL.height;
    const outside = upright ? Math.max(0, -top, bottom - room.height) : Math.max(0, -left, right - room.width);
    const cost = covered({ left, top, right, bottom }) + outside * 100;
    if (cost < best.cost) best = { side, cost };
  }
  return best.side;
}
