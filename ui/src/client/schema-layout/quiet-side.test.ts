import { expect, it } from "vitest";
import { quietSide } from "@/client/schema-layout/quiet-side";

const WINDOW = { width: 1400, height: 900 };

function line(points: [number, number][], startSide: 1 | -1, endSide: 1 | -1) {
  const [start, end] = [points[0]!, points.at(-1)!];
  return {
    points,
    start: { x: start[0], y: start[1], side: startSide },
    end: { x: end[0], y: end[1], side: endSide },
  };
}

it("opens below a line that runs across", () => {
  const across = line(
    [
      [200, 400],
      [1200, 400],
    ],
    1,
    -1,
  );
  expect(quietSide([across], { x: 700, y: 400 }, WINDOW)).toBe("bottom");
});

it("opens away from both cards when the line bends around them", () => {
  const bracket = line(
    [
      [700, 300],
      [680, 300],
      [680, 600],
      [700, 600],
    ],
    -1,
    -1,
  );
  expect(quietSide([bracket], { x: 680, y: 450 }, WINDOW)).toBe("left");
});

it("stays inside the window", () => {
  const low = line(
    [
      [200, 860],
      [1200, 860],
    ],
    1,
    -1,
  );
  expect(quietSide([low], { x: 700, y: 860 }, WINDOW)).toBe("top");
  expect(quietSide([low], { x: 180, y: 200 }, { width: 360, height: 740 })).toBe("bottom");
});
