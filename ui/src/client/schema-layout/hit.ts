import type { RoutedWire } from "@/client/schema-layout/route";

type Point = readonly [number, number];
type Piece = { upright: boolean; at: number; low: number; high: number };

const AS_ONE = 0.5;

function pieceOf([x1, y1]: Point, [x2, y2]: Point): Piece {
  const upright = Math.abs(y2 - y1) > Math.abs(x2 - x1);
  return upright
    ? { upright, at: x1, low: Math.min(y1, y2), high: Math.max(y1, y2) }
    : { upright, at: y1, low: Math.min(x1, x2), high: Math.max(x1, x2) };
}

export function wiresAt<Wire extends RoutedWire>(
  wires: readonly Wire[],
  { x, y }: { x: number; y: number },
  reach: number,
  asOne = AS_ONE,
): Wire[] {
  let best: { piece: Piece; wire: Wire; away: number } | null = null;
  for (const wire of wires) {
    for (let i = 1; i < wire.points.length; i += 1) {
      const piece = pieceOf(wire.points[i - 1]!, wire.points[i]!);
      const [across, along] = piece.upright ? [x, y] : [y, x];
      const past = Math.max(piece.low - along, 0, along - piece.high);
      const away = Math.hypot(across - piece.at, past);
      if (away <= reach && (!best || away < best.away)) best = { piece, wire, away };
    }
  }
  if (!best) return [];

  const { piece, wire: nearest } = best;
  const along = Math.max(piece.low, Math.min(piece.high, piece.upright ? y : x));
  const together = wires.filter(
    (wire) =>
      wire !== nearest &&
      wire.points.some((to, i) => {
        if (i === 0) return false;
        const other = pieceOf(wire.points[i - 1]!, to);
        return (
          other.upright === piece.upright &&
          Math.abs(other.at - piece.at) <= asOne &&
          other.low <= along + AS_ONE &&
          other.high >= along - AS_ONE
        );
      }),
  );
  return [nearest, ...together];
}
