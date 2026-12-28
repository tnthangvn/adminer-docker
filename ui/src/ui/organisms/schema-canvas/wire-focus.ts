import { type Box, type SchemaWire, spreadWires } from "@/client/schema-layout/layout";
import type { SchemaLink } from "@/client/schema-layout/model";
import type { QuietSide } from "@/client/schema-layout/quiet-side";

export type Dimming = "nothing" | "lines" | "all";
export type Marks = ReadonlyMap<string, number[]>;
export type Lit = { wires: SchemaWire[]; marks: ReadonlyMap<string, Marks>; dimming: Dimming; flowing: boolean };

const NO_LINKS: SchemaLink[] = [];
const NOTHING: Lit = { wires: [], marks: new Map(), dimming: "nothing", flowing: false };

export function lightUp(
  wires: readonly SchemaWire[],
  colours: ReadonlyMap<string, number>,
  options: { dimming: Dimming; flowing?: boolean; spread?: { cards: ReadonlyMap<string, Box>; gap: number } },
): Lit {
  const marks = new Map<string, Map<string, number[]>>();
  const mark = (table: string, columns: string[], colour: number) => {
    const rows = marks.get(table) ?? new Map<string, number[]>();
    marks.set(table, rows);
    for (const column of columns) rows.set(column, [...(rows.get(column) ?? []), colour]);
  };
  for (const { link } of wires) {
    const colour = colours.get(link.id) ?? 0;
    mark(link.from, link.columns, colour);
    mark(link.to, link.key.referencedColumns, colour);
  }
  const { dimming, flowing = false, spread } = options;
  return { wires: spread ? spreadWires(wires, spread.cards, spread.gap) : [...wires], marks, dimming, flowing };
}

export class WireFocus {
  private resting = NOTHING;
  private hovered: Lit | null = null;
  private pinned: Lit | null = null;
  private lit = NOTHING;
  private named = NO_LINKS;
  private label: HTMLElement | null = null;
  private readonly listeners = new Set<() => void>();

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  };

  snapshot = () => this.lit;

  attachLabel = (label: HTMLElement | null) => {
    this.label = label;
  };

  placeLabel(x: number, y: number, { width, height }: { width: number; height: number }) {
    if (!this.label) return;
    const [isRight, isLow] = [x > width / 2, y > height / 2];
    const at = `${x + (isRight ? -14 : 14)}px, ${y + (isLow ? -12 : 18)}px`;
    this.label.style.transform = `translate(${at}) translate(${isRight ? "-100%" : "0"}, ${isLow ? "-100%" : "0"})`;
  }

  namedLinks = () => this.named;

  marksOf(table: string): Marks | undefined {
    return this.lit.marks.get(table);
  }

  rest(lit: Lit | null) {
    this.resting = lit ?? NOTHING;
    this.settle();
  }

  hover(lit: Lit | null) {
    this.hovered = lit;
    this.settle();
  }

  pin(lit: Lit | null) {
    this.pinned = lit;
    if (lit) this.hovered = null;
    this.settle();
  }

  get isPinned() {
    return this.pinned !== null;
  }

  private settle() {
    const next = this.pinned ?? this.hovered ?? this.resting;
    if (next === this.lit) return;
    this.lit = next;
    this.named = next === this.hovered && next.flowing ? next.wires.map(({ link }) => link) : NO_LINKS;
    for (const listener of this.listeners) listener();
  }
}

export type Asked = { id: number; links: SchemaLink[]; anchor: () => DOMRect; at: Element | null; side: QuietSide };
