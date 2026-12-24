import { type PointerEvent, useCallback } from "react";
import type { SchemaLayout } from "@/client/schema-layout/layout";
import type { Viewport } from "@/ui/organisms/schema-canvas/viewport";

const WIDTH = 196;
const MAX_HEIGHT = 180;

type MinimapProps = { layout: SchemaLayout; selected: string | null; viewport: Viewport };

export function Minimap({ layout, selected, viewport }: MinimapProps) {
  const scale = Math.min(WIDTH / layout.width, MAX_HEIGHT / layout.height);
  const chosen = selected === null ? undefined : layout.cards.get(selected);

  const trackView = useCallback(
    (view: SVGRectElement) =>
      viewport.onMove(({ x, y, k, width, height }) => {
        view.setAttribute("x", String(-x / k));
        view.setAttribute("y", String(-y / k));
        view.setAttribute("width", String(width / k));
        view.setAttribute("height", String(height / k));
      }),
    [viewport],
  );
  const moveTo = (event: PointerEvent<SVGSVGElement>) => {
    const bounds = event.currentTarget.getBoundingClientRect();
    viewport.lookAt((event.clientX - bounds.left) / scale, (event.clientY - bounds.top) / scale);
  };

  return (
    <div className="schema-panel pointer-events-auto p-1.5" data-minimap>
      <svg
        aria-hidden
        viewBox={`0 0 ${layout.width} ${layout.height}`}
        width={layout.width * scale}
        height={layout.height * scale}
        className="block cursor-crosshair touch-none overflow-hidden"
        onPointerDown={(event) => {
          event.currentTarget.setPointerCapture(event.pointerId);
          moveTo(event);
        }}
        onPointerMove={(event) => event.buttons > 0 && moveTo(event)}
      >
        {layout.groups.map((group) => (
          <rect
            key={group.key}
            x={group.x}
            y={group.y}
            width={group.width}
            height={group.height}
            className="fill-raise"
          />
        ))}
        <path
          className="fill-wire"
          d={[...layout.cards.values()].map((c) => `M${c.x} ${c.y}h${c.width}v${c.height}h${-c.width}z`).join("")}
        />
        {chosen && (
          <rect x={chosen.x} y={chosen.y} width={chosen.width} height={chosen.height} className="fill-amber" />
        )}
        <rect ref={trackView} className="fill-sel stroke-amber" strokeWidth={1.5 / scale} />
      </svg>
    </div>
  );
}
