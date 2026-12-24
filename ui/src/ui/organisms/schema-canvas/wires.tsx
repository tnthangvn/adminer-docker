import { type CSSProperties, memo, useMemo } from "react";
import type { SchemaWire } from "@/client/schema-layout/layout";

type Marks = { length: number; spread: number; bar: number };

const NEAR_MARKS: Marks = { length: 18, spread: 8, bar: 10 };
const FAR_MARKS: Marks = { length: 28, spread: 9, bar: 16 };
const MAX_DRAWN = 600;
const STAGGER_MS = 500;

function endMarks({ link, start, end }: SchemaWire, { length, spread, bar }: Marks): string {
  const line = (x: number, y: number) => `M${x} ${y - spread}V${y + spread}`;
  const tip = start.x + start.side * length;
  const child = link.unique
    ? line(start.x + start.side * bar, start.y)
    : `M${tip} ${start.y}L${start.x} ${start.y - spread}M${tip} ${start.y}L${start.x} ${start.y + spread}`;
  return child + line(end.x + end.side * bar, end.y);
}

type WiresProps = { wires: SchemaWire[]; width: number; far: boolean; showShared: boolean; dim: boolean };

export const Wires = memo(function Wires({ wires, width, far, showShared, dim }: WiresProps) {
  const bundles = useMemo(() => {
    const byParent = new Map<string, SchemaWire[]>();
    for (const wire of wires) {
      const key = JSON.stringify([wire.link.to, wire.link.viaJoinTable]);
      byParent.set(key, [...(byParent.get(key) ?? []), wire]);
    }
    return [...byParent].map(([key, own]) => ({
      key,
      shared: own[0]!.link.toSharedTable,
      join: own[0]!.link.viaJoinTable,
      delay: Math.round((STAGGER_MS * own[0]!.end.x) / width),
      path: own.map((wire) => wire.path).join(""),
      near: own.map((wire) => endMarks(wire, NEAR_MARKS)).join(""),
      far: own.map((wire) => endMarks(wire, FAR_MARKS)).join(""),
    }));
  }, [wires, width]);
  const drawn = wires.length <= MAX_DRAWN;

  return (
    <g className="schema-wires" data-dim={dim || undefined}>
      {bundles
        .filter(({ shared }) => showShared || !shared)
        .map((bundle) => (
          <g key={bundle.key} data-wire-bundle style={{ "--delay": `${bundle.delay}ms` } as CSSProperties}>
            <path
              className={drawn ? "schema-wire schema-draw" : "schema-wire"}
              data-join={bundle.join || undefined}
              pathLength={1}
              d={bundle.path}
            />
            <path
              className={drawn ? "schema-wire schema-appear" : "schema-wire"}
              data-join={bundle.join || undefined}
              d={far ? bundle.far : bundle.near}
            />
          </g>
        ))}
    </g>
  );
});

export const LitWires = memo(function LitWires({ wires, far }: { wires: SchemaWire[]; far: boolean }) {
  const labels = new Map(
    wires.flatMap(({ link, start, end }) => [
      [
        `${start.x},${start.y}`,
        { x: start.x + start.side * 25, y: start.y - 6, text: link.unique ? "1" : "n" },
      ] as const,
      [`${end.x},${end.y}`, { x: end.x + end.side * 20, y: end.y - 10, text: "1" }] as const,
    ]),
  );

  return (
    <g>
      {wires.map((wire) => {
        const join = wire.link.viaJoinTable || undefined;
        return (
          <g key={wire.link.id} data-wire={wire.link.id}>
            <path className="schema-lit schema-draw" data-join={join} pathLength={1} d={wire.path} />
            <path className="schema-lit" data-join={join} d={endMarks(wire, far ? FAR_MARKS : NEAR_MARKS)} />
            <path className="schema-flow schema-flow-in" d={wire.path} />
          </g>
        );
      })}
      {!far &&
        [...labels].map(([key, { x, y, text }]) => (
          <text key={key} className="schema-end-label" textAnchor="middle" x={x} y={y}>
            {text}
          </text>
        ))}
    </g>
  );
});
