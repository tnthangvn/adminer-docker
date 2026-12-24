import { useRef } from "react";

const KEY_STEP = 16;

type ResizeHandleProps = {
  label: string;
  width: number;
  onMove: (width: number) => void;
  onEnd: (width: number) => void;
};

export function ResizeHandle({ label, width, onMove, onEnd }: ResizeHandleProps) {
  const drag = useRef<{ x: number; width: number } | null>(null);

  return (
    <span
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuenow={Math.round(width)}
      tabIndex={0}
      onPointerDown={(event) => {
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = { x: event.clientX, width };
      }}
      onPointerMove={(event) => {
        if (drag.current) onMove(drag.current.width + event.clientX - drag.current.x);
      }}
      onPointerUp={() => {
        if (drag.current && drag.current.width !== width) onEnd(width);
        drag.current = null;
      }}
      onKeyDown={(event) => {
        if (event.key === "ArrowLeft") onEnd(width - KEY_STEP);
        if (event.key === "ArrowRight") onEnd(width + KEY_STEP);
      }}
      className="absolute inset-y-0 right-0 w-2 cursor-col-resize touch-none border-r-2 border-transparent -outline-offset-2! hover:border-wire focus-visible:border-wire active:border-amber max-desktop:w-4"
    />
  );
}
