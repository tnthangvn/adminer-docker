import { describe, expect, it } from "vitest";
import { FAKE_SCHEMA, fakeGraph } from "@/client/schema-layout/fake-graph";
import { fanOut, legsFromParent, partWays, pathLength } from "@/client/schema-layout/fan";
import { groupTables } from "@/client/schema-layout/groups";
import { layoutSchema } from "@/client/schema-layout/layout";
import { buildSchemaModel } from "@/client/schema-layout/model";

const model = buildSchemaModel(fakeGraph(120), FAKE_SCHEMA);
const layout = layoutSchema(model, groupTables(model), { allColumns: false, aspect: 1.9 });
const wiresOf = (name: string) => layout.wires.filter(({ link }) => link.from === name || link.to === name);
const names = [...model.tables.keys()].filter((name) => {
  const count = wiresOf(name).length;
  return count > 1 && count <= 14;
});

function overlaps(wires: ReturnType<typeof fanOut>): string[] {
  const pieces = wires.flatMap(({ link, points }) =>
    points.slice(1).map((to, i) => {
      const from = points[i]!;
      const upright = Math.abs(from[0] - to[0]) < 0.01;
      const [a, b, at] = upright ? [from[1], to[1], to[0]] : [from[0], to[0], to[1]];
      return { id: link.id, upright, at, low: Math.min(a, b), high: Math.max(a, b) };
    }),
  );
  return pieces.flatMap((one, i) =>
    pieces
      .slice(i + 1)
      .filter(
        (two) =>
          one.id !== two.id &&
          one.upright === two.upright &&
          Math.abs(one.at - two.at) < 1.5 &&
          Math.min(one.high, two.high) - Math.max(one.low, two.low) > 12,
      )
      .map((two) => `${one.id} / ${two.id}`),
  );
}

describe("fanOut", () => {
  it("draws the lines of a table next to each other instead of on top", () => {
    const touching = names.filter((name) => overlaps(fanOut(wiresOf(name), layout.cards, 5)).length > 0);
    expect(names.length).toBeGreaterThan(30);
    expect(touching).toEqual([]);
  });

  it("keeps every line upright or level, on its card and out of other cards", () => {
    for (const name of names) {
      for (const { points, link, start, end } of fanOut(wiresOf(name), layout.cards, 5)) {
        const [from, to] = [layout.cards.get(link.from)!, layout.cards.get(link.to)!];
        expect(start.y).toBeGreaterThan(from.y);
        expect(start.y).toBeLessThan(from.y + from.height);
        expect(end.y).toBeGreaterThan(to.y);
        expect(end.y).toBeLessThan(to.y + to.height);
        points.slice(1).forEach(([x, y], i) => {
          const [px, py] = points[i]!;
          expect(Math.min(Math.abs(x - px), Math.abs(y - py))).toBeLessThan(0.01);
          const [left, right] = [Math.min(x, px), Math.max(x, px)];
          const [top, bottom] = [Math.min(y, py), Math.max(y, py)];
          const hit = [...layout.cards.values()].find(
            (box) => left < box.x + box.width && right > box.x && top < box.y + box.height && bottom > box.y,
          );
          expect(hit?.name).toBeUndefined();
        });
      }
    }
  });

  it("leaves a single line where it was", () => {
    const [wire] = layout.wires;
    expect(fanOut([wire!], layout.cards, 5)[0]!.points).toEqual(wire!.points);
  });
});

describe("shared pieces", () => {
  it("splits a line into its own part and the part it shares", () => {
    const shared = layout.wires.filter(({ endsShared }) => endsShared);
    expect(shared.length).toBeGreaterThan(20);
    expect(shared.length).toBeLessThan(layout.wires.length);
  });

  it("measures how far two lines run together from the parent", () => {
    const near = legsFromParent([
      [0, 50],
      [40, 50],
      [40, 100],
      [90, 100],
    ]);
    const far = legsFromParent([
      [0, 0],
      [40, 0],
      [40, 100],
      [90, 100],
    ]);
    expect(partWays(near, far)).toEqual({ order: -1, common: 100 });
    expect(partWays(far, near)).toEqual({ order: 1, common: 100 });
    expect(
      pathLength([
        [0, 50],
        [40, 50],
        [40, 100],
      ]),
    ).toBe(90);
  });
});
