import { describe, expect, it } from "vitest";
import { FAKE_SCHEMA, foreignKey, table } from "@/client/schema-layout/fake-graph";
import { wiresAt } from "@/client/schema-layout/hit";
import { buildSchemaModel } from "@/client/schema-layout/model";
import type { RoutedWire } from "@/client/schema-layout/route";

const NAMES = ["vessel", "beacon", "crane"];
const { links } = buildSchemaModel(
  {
    tables: [...NAMES, "dock"].map((name) => table(name)),
    foreignKeys: NAMES.map((name) => foreignKey(name, ["id"], "dock")),
  },
  FAKE_SCHEMA,
);

function wire(from: string, points: [number, number][]): RoutedWire {
  const [start, end] = [points[0]!, points.at(-1)!];
  return {
    link: links.find((link) => link.from === from)!,
    points,
    start: { x: start[0], y: start[1], side: 1 },
    end: { x: end[0], y: end[1], side: -1 },
  };
}

const vessel = wire("vessel", [
  [0, 0],
  [50, 0],
  [50, 200],
  [100, 200],
]);
const beacon = wire("beacon", [
  [0, 100],
  [50, 100],
  [50, 200],
  [100, 200],
]);
const crane = wire("crane", [
  [0, 150],
  [58, 150],
  [58, 300],
  [100, 300],
]);
const at = (x: number, y: number, reach = 6) =>
  wiresAt([vessel, beacon, crane], { x, y }, reach).map(({ link }) => link.from);

describe("wiresAt", () => {
  it("finds a line within reach and nothing further away", () => {
    expect(at(20, 5)).toEqual(["vessel"]);
    expect(at(20, 7)).toEqual([]);
    expect(at(-5, 0)).toEqual(["vessel"]);
    expect(at(-7, 0)).toEqual([]);
  });

  it("reaches further when the view is zoomed out", () => {
    expect(at(20, 30, 6 / 0.2)).toEqual(["vessel"]);
  });

  it("prefers the nearest of several lines", () => {
    expect(at(57, 250)).toEqual(["crane"]);
    expect(at(55, 180)).toEqual(["crane"]);
  });

  it("returns every line on a shared piece, and only there", () => {
    expect(at(51, 170).toSorted()).toEqual(["beacon", "vessel"]);
    expect(at(80, 201).toSorted()).toEqual(["beacon", "vessel"]);
    expect(at(50, 50)).toEqual(["vessel"]);
  });

  it("does not take a crossing for a shared piece", () => {
    const across = wire("crane", [
      [0, 50],
      [100, 50],
    ]);
    expect(wiresAt([vessel, across], { x: 50, y: 40 }, 6)).toEqual([vessel]);
    expect(wiresAt([vessel, across], { x: 50, y: 50 }, 6)).toHaveLength(1);
  });
});
