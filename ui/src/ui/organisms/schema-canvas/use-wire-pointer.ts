import { type MouseEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { wiresAt } from "@/client/schema-layout/hit";
import type { SchemaWire } from "@/client/schema-layout/layout";
import type { SchemaLink } from "@/client/schema-layout/model";
import { quietSide } from "@/client/schema-layout/quiet-side";
import type { WireEnd } from "@/client/schema-layout/route";
import type { Viewport } from "@/ui/organisms/schema-canvas/viewport";
import type { Asked, Lit, WireFocus } from "@/ui/organisms/schema-canvas/wire-focus";

const MOUSE_REACH = 6;
const TOUCH_REACH = 16;
const AS_ONE = 1;
const HOVER_MS = 70;

type Where = Pick<Asked, "anchor"> & Partial<Pick<Asked, "at" | "side">>;

type WirePointerOptions = {
  viewport: Viewport;
  focus: WireFocus;
  wires: SchemaWire[];
  lightLinks: (links: SchemaLink[]) => Lit;
  lightTable?: (table: string) => Lit;
};

export function useWirePointer({ viewport, focus, wires, lightLinks, lightTable }: WirePointerOptions) {
  const [asked, setAsked] = useState<(Asked & { wires: SchemaWire[] }) | null>(null);
  const times = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const over = useRef("");
  const isTouch = useRef(false);

  const find = ({ target, clientX, clientY }: { target: EventTarget; clientX: number; clientY: number }) => {
    if ((target as Element).closest("[data-table], [data-group-name]")) return [];
    const { x, y, k } = viewport.locate(clientX, clientY);
    return wiresAt(wires, { x, y }, (isTouch.current ? TOUCH_REACH : MOUSE_REACH) / k, AS_ONE / k);
  };

  const leave = () => {
    if (over.current === "") return;
    over.current = "";
    viewport.flag("line", null);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => focus.hover(null), HOVER_MS);
  };
  const enter = (key: string, light: () => Lit) => {
    if (over.current === key) return;
    const wasOnLine = over.current.startsWith("line");
    over.current = key;
    clearTimeout(timer.current);
    const show = () => focus.hover(light());
    if (wasOnLine && key.startsWith("line")) show();
    else timer.current = setTimeout(show, HOVER_MS);
  };

  const onPointerMove = (event: PointerEvent) => {
    if (event.pointerType === "touch" || event.buttons > 0 || focus.isPinned) {
      leave();
      return;
    }
    isTouch.current = false;
    const table = (event.target as Element).closest<HTMLElement>("[data-table]")?.dataset.table;
    if (table !== undefined) {
      viewport.flag("line", null);
      if (lightTable) enter(`table ${table}`, () => lightTable(table));
      else leave();
      return;
    }
    const links = find(event).map(({ link }) => link);
    if (links.length === 0) {
      leave();
      return;
    }
    const bounds = event.currentTarget.getBoundingClientRect();
    focus.placeLabel(event.clientX - bounds.left, event.clientY - bounds.top, bounds);
    viewport.flag("line", "");
    enter(`line ${links.map(({ id }) => id).join()}`, () => lightLinks(links));
  };

  const ask = (links: SchemaLink[], { at = null, side = "bottom", anchor }: Where) => {
    clearTimeout(timer.current);
    over.current = "";
    viewport.flag("line", null);
    focus.pin(lightLinks(links));
    times.current += 1;
    setAsked({ id: times.current, links, anchor, at, side, wires });
  };
  const close = () => {
    focus.pin(null);
    setAsked(null);
  };
  const click = (event: MouseEvent): boolean => {
    const found = find(event);
    if (found.length === 0) {
      if (asked) close();
      return false;
    }
    const { x, y } = viewport.locate(event.clientX, event.clientY);
    const place = (end: WireEnd): WireEnd => {
      const spot = viewport.onScreen(end.x, end.y);
      return { x: spot.x, y: spot.y, side: end.side };
    };
    const lines = found.map(({ points, start, end }) => ({
      points: points.map(([left, top]): [number, number] => {
        const spot = viewport.onScreen(left, top);
        return [spot.x, spot.y];
      }),
      start: place(start),
      end: place(end),
    }));
    const side = quietSide(
      lines,
      { x: event.clientX, y: event.clientY },
      { width: window.innerWidth, height: window.innerHeight },
    );
    ask(
      found.map(({ link }) => link),
      { side, anchor: () => viewport.onScreen(x, y) },
    );
    return true;
  };

  useEffect(() => () => clearTimeout(timer.current), []);
  useEffect(() => {
    focus.hover(null);
    focus.pin(null);
  }, [focus, wires]);
  useEffect(() => {
    const show = () => {
      const { dimming } = focus.snapshot();
      viewport.flag("dimming", dimming === "nothing" ? null : dimming);
    };
    show();
    return focus.subscribe(show);
  }, [focus, viewport]);

  return {
    asked: asked?.wires === wires ? asked : null,
    ask,
    light: lightLinks,
    close,
    click,
    show: (links: SchemaLink[]) => focus.pin(lightLinks(links)),
    handlers: {
      onPointerDown: (event: PointerEvent) => void (isTouch.current = event.pointerType === "touch"),
      onPointerMove,
      onPointerOver: onPointerMove,
      onPointerLeave: leave,
    },
  };
}
