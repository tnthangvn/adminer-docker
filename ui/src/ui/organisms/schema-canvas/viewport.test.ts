import { expect, it } from "vitest";
import { betweenViews, frameView, windowStart, zoomView } from "@/ui/organisms/schema-canvas/viewport";

it("keeps the point under the pointer still while zooming, within the limits", () => {
  const view = { x: 40, y: -20, k: 0.5 };
  const at = { x: 300, y: 200 };
  const zoomed = zoomView(view, at, 1.5, 0.05);
  expect(zoomed.k).toBe(0.75);
  expect((at.x - zoomed.x) / zoomed.k).toBeCloseTo((at.x - view.x) / view.k);
  expect((at.y - zoomed.y) / zoomed.k).toBeCloseTo((at.y - view.y) / view.k);
  expect(zoomView(view, at, 100, 0.05).k).toBe(2);
  expect(zoomView(view, at, 0.001, 0.05).k).toBe(0.05);
});

it("fits a box into the room left by the panels", () => {
  const view = frameView(
    { x: 100, y: 100, width: 2000, height: 500 },
    { width: 1000, height: 700 },
    { top: 80, right: 320, bottom: 60, left: 20 },
    1,
  );
  expect(view.k).toBeCloseTo(0.33);
  expect(100 * view.k + view.x).toBeCloseTo(20);
  expect(2100 * view.k + view.x).toBeCloseTo(680);
  expect(100 * view.k + view.y).toBeGreaterThan(80);
});

it("looks at a point without leaving room unused", () => {
  expect(windowStart(500, 200, 1000)).toBe(400);
  expect(windowStart(50, 200, 1000)).toBe(0);
  expect(windowStart(980, 200, 1000)).toBe(800);
  expect(windowStart(50, 200, 100)).toBe(-50);
});

it("flies from one view to exactly the other", () => {
  const from = { x: 10, y: 20, k: 0.2 };
  const to = { x: -500, y: -300, k: 1 };
  const size = { width: 800, height: 600 };
  for (const [progress, expected] of [
    [0, from],
    [1, to],
  ] as const) {
    const view = betweenViews(from, to, size, progress);
    for (const key of ["x", "y", "k"] as const) expect(view[key]).toBeCloseTo(expected[key]);
  }
});
