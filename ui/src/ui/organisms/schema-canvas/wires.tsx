import { type CSSProperties, memo, useMemo, useSyncExternalStore } from "react";
import type { SchemaWire } from "@/client/schema-layout/layout";
import { kindOf } from "@/client/schema-layout/relations";
import type { WireFocus } from "@/ui/organisms/schema-canvas/wire-focus";

type Marks = { length: number; spread: number; bar: number };
type Colours = ReadonlyMap<string, number>;

const NEAR_MARKS: Marks = { length: 18, spread: 8, bar: 10 };
const FAR_MARKS: Marks = { length: 28, spread: 9, bar: 16 };
const ROOM_FOR_LABEL = 14;

export const lineColour = (colour: number, room?: number) =>
  ({ "--line": `var(--line-${colour + 1})`, "--room": room }) as CSSProperties;

function startMark({ link, start, startRoom }: SchemaWire, { length, spread, bar }: Marks): string {
  const half = Math.min(spread, Math.max(2, startRoom / 2));
  const tip = start.x + start.side * length;
  return kindOf(link) === "1-1"
    ? `M${start.x + start.side * bar} ${start.y - half}V${start.y + half}`
    : `M${tip} ${start.y}L${start.x} ${start.y - half}M${tip} ${start.y}L${start.x} ${start.y + half}`;
}

function endMark({ end, endRoom }: SchemaWire, { spread, bar }: Marks): string {
  const half = Math.min(spread, endRoom < ROOM_FOR_LABEL ? endRoom / 2 : spread);
  return `M${end.x + end.side * bar} ${end.y - half}V${end.y + half}`;
}

type WiresProps = {
  wires: SchemaWire[];
  colours: Colours;
  far: boolean;
  dim?: boolean;
};

export const Wires = memo(function Wires({ wires, colours, far, dim }: WiresProps) {
  const groups = useMemo(() => {
    const byColour = new Map<number, SchemaWire[]>();
    for (const wire of wires) {
      const colour = colours.get(wire.link.id) ?? 0;
      byColour.set(colour, [...(byColour.get(colour) ?? []), wire]);
    }
    return [...byColour].map(([colour, own]) => {
      const draw = (marks: Marks) =>
        own
          .map((wire) => wire.ownPath + startMark(wire, marks) + (wire.endsShared ? "" : endMark(wire, marks)))
          .join("");
      return { colour, near: draw(NEAR_MARKS), far: draw(FAR_MARKS) };
    });
  }, [wires, colours]);
  const trunks = useMemo(() => {
    const shared = wires.filter((wire) => wire.endsShared);
    const draw = (marks: Marks) => shared.map((wire) => wire.trunkPath + endMark(wire, marks)).join("");
    return { near: draw(NEAR_MARKS), far: draw(FAR_MARKS) };
  }, [wires]);

  return (
    <g className="schema-wires" data-dim={dim || undefined}>
      {groups.map((group) => (
        <path
          key={group.colour}
          data-wire-group
          className="schema-wire"
          style={lineColour(group.colour)}
          d={far ? group.far : group.near}
        />
      ))}
      <path className="schema-wire schema-trunk" d={far ? trunks.far : trunks.near} />
    </g>
  );
});

export const LitWires = memo(function LitWires({
  focus,
  colours,
  far,
}: {
  focus: WireFocus;
  colours: Colours;
  far: boolean;
}) {
  const { wires, flowing } = useSyncExternalStore(focus.subscribe, focus.snapshot);
  const marks = far ? FAR_MARKS : NEAR_MARKS;
  const styleOf = ({ link, room }: SchemaWire) => lineColour(colours.get(link.id) ?? 0, room);
  const crowdedEnds = new Map(
    wires
      .filter((wire) => wire.endRoom < ROOM_FOR_LABEL)
      .toSorted((a, b) => b.end.y - a.end.y)
      .map(({ link, end }) => [`${link.to} ${end.side}`, end]),
  );

  return (
    <g>
      {wires.map((wire) => (
        <g key={wire.link.id} data-wire={wire.link.id} style={styleOf(wire)}>
          <path className="schema-lit" d={wire.path + startMark(wire, marks) + endMark(wire, marks)} />
          {flowing && <path className="schema-flow" d={wire.path} />}
        </g>
      ))}
      {!far &&
        wires.map((wire) => (
          <g key={wire.link.id} style={styleOf(wire)}>
            <text
              className="schema-end-label"
              textAnchor="middle"
              x={wire.start.x + wire.start.side * 25}
              y={wire.start.y - 6}
            >
              {kindOf(wire.link) === "1-1" ? "1" : "n"}
            </text>
            {wire.endRoom >= ROOM_FOR_LABEL && (
              <text
                className="schema-end-label"
                textAnchor="middle"
                x={wire.end.x + wire.end.side * 20}
                y={wire.end.y - 10}
              >
                1
              </text>
            )}
          </g>
        ))}
      {!far &&
        [...crowdedEnds].map(([key, end]) => (
          <text key={key} className="schema-end-label" textAnchor="middle" x={end.x + end.side * 20} y={end.y - 8}>
            1
          </text>
        ))}
    </g>
  );
});
