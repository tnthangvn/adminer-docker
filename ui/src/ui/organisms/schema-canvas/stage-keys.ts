import type { KeyboardEvent } from "react";
import type { Viewport } from "@/ui/organisms/schema-canvas/viewport";

const PAN_STEP = 80;

const ARROWS: Record<string, [number, number]> = {
  ArrowLeft: [PAN_STEP, 0],
  ArrowRight: [-PAN_STEP, 0],
  ArrowUp: [0, PAN_STEP],
  ArrowDown: [0, -PAN_STEP],
};

export function moveWithKeys(event: KeyboardEvent, viewport: Viewport, others: Record<string, () => void> = {}) {
  if (event.target !== event.currentTarget || event.ctrlKey || event.metaKey || event.altKey) return;
  const arrow = ARROWS[event.key];
  if (arrow) viewport.pan(...arrow);
  else if (event.key === "+" || event.key === "=") viewport.zoomBy(1.25);
  else if (event.key === "-") viewport.zoomBy(0.8);
  else if (event.key === "0") viewport.fit();
  else if (others[event.key]) others[event.key]!();
  else return;
  event.preventDefault();
}
