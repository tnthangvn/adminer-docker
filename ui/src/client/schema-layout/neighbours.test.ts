import { describe, expect, it } from "vitest";
import { column, FAKE_SCHEMA, fakeGraph, foreignKey, table } from "@/client/schema-layout/fake-graph";
import type { SchemaLayout } from "@/client/schema-layout/layout";
import { buildSchemaModel, type SchemaGraph } from "@/client/schema-layout/model";
import { layoutNeighbours } from "@/client/schema-layout/neighbours";

const OPTIONS = { allColumns: false, aspect: 1.5 };

const GRAPH: SchemaGraph = {
  tables: [
    table("vessel", [column("port_id"), column("parent_id"), column("note", "text")]),
    table("port"),
    table("cargo", [column("vessel_id"), column("port_id")]),
    table("crew", [column("vessel_id")]),
    table("far", [column("port_id")]),
  ],
  foreignKeys: [
    foreignKey("vessel", ["port_id"], "port"),
    foreignKey("vessel", ["parent_id"], "vessel"),
    foreignKey("cargo", ["vessel_id"], "vessel"),
    foreignKey("cargo", ["port_id"], "port"),
    foreignKey("crew", ["vessel_id"], "vessel"),
    foreignKey("far", ["port_id"], "port"),
  ],
};

function hub(incoming: number, outgoing: number): SchemaGraph {
  const before = Array.from({ length: incoming }, (_, i) => `log_${String(i).padStart(2, "0")}`);
  const after = Array.from({ length: outgoing }, (_, i) => `port_${i}`);
  return {
    tables: [
      table(
        "vessel",
        after.map((name) => column(`${name}_id`)),
      ),
      ...before.map((name) => table(name, [column("vessel_id")])),
      ...after.map((name) => table(name)),
    ],
    foreignKeys: [
      ...before.map((name) => foreignKey(name, ["vessel_id"], "vessel")),
      ...after.map((name) => foreignKey("vessel", [`${name}_id`], name)),
    ],
  };
}

const around = (graph: SchemaGraph, name: string, options = OPTIONS) =>
  layoutNeighbours(buildSchemaModel(graph, FAKE_SCHEMA), name, options);

function throughCards({ wires, cards }: SchemaLayout): string[] {
  return wires.flatMap(({ link, points }) =>
    points.slice(1).flatMap(([x, y], i) => {
      const [px, py] = points[i]!;
      const [left, right, top, bottom] = [Math.min(x, px), Math.max(x, px), Math.min(y, py), Math.max(y, py)];
      return [...cards.values()]
        .filter((box) => left < box.x + box.width && right > box.x && top < box.y + box.height && bottom > box.y)
        .map((box) => `${link.id} ${box.name}`);
    }),
  );
}

function closestParallel({ wires }: SchemaLayout): number {
  const pieces = wires.flatMap(({ points, link }) =>
    points.slice(1).map((to, i) => {
      const from = points[i]!;
      const upright = Math.abs(from[0] - to[0]) < 0.01;
      const [a, b, at] = upright ? [from[1], to[1], to[0]] : [from[0], to[0], to[1]];
      return { id: link.id, upright, at, low: Math.min(a, b), high: Math.max(a, b) };
    }),
  );
  let closest = Infinity;
  pieces.forEach((one, i) => {
    for (const two of pieces.slice(i + 1)) {
      if (one.id === two.id || one.upright !== two.upright) continue;
      if (Math.min(one.high, two.high) - Math.max(one.low, two.low) > 1) {
        closest = Math.min(closest, Math.abs(one.at - two.at));
      }
    }
  });
  return closest;
}

describe("layoutNeighbours", () => {
  it("holds the table and its direct neighbours, each on its side", () => {
    const { layout, model, pointsHere, pointedAt } = around(GRAPH, "vessel");
    expect([...layout.cards.keys()].toSorted()).toEqual(["cargo", "crew", "port", "vessel"]);
    expect(pointsHere).toEqual(["cargo", "crew"]);
    expect(pointedAt).toEqual(["port"]);
    const x = (name: string) => layout.cards.get(name)!.x;
    expect(x("cargo")).toBeLessThan(x("vessel"));
    expect(x("crew")).toBeLessThan(x("vessel"));
    expect(x("port")).toBeGreaterThan(x("vessel"));
    expect(layout.wires.map(({ link }) => `${link.from}>${link.to}`).toSorted()).toEqual([
      "cargo>vessel",
      "crew>vessel",
      "vessel>port",
      "vessel>vessel",
    ]);
    expect(model.tables.get("cargo")!.foreignKeys).toHaveLength(1);
  });

  it("grows only the middle card when every column is shown", () => {
    const few = around(GRAPH, "vessel").layout.cards;
    const all = around(GRAPH, "vessel", { ...OPTIONS, allColumns: true }).layout.cards;
    expect(all.get("vessel")!.height).toBeGreaterThanOrEqual(few.get("vessel")!.height);
    expect(all.get("cargo")!.height).toBe(few.get("cargo")!.height);
  });

  it("stands alone without relations", () => {
    const { layout } = around({ tables: [table("scrap")], foreignKeys: [] }, "scrap");
    expect(layout.cards.size).toBe(1);
    expect(layout.wires).toEqual([]);
  });

  it.each([
    [1, 0],
    [0, 6],
    [4, 5],
    [12, 3],
    [35, 6],
    [60, 0],
  ])("keeps lines off the cards and apart with %i tables pointing here and %i pointed at", (incoming, outgoing) => {
    const { layout } = around(hub(incoming, outgoing), "vessel");
    expect(throughCards(layout)).toEqual([]);
    expect(closestParallel(layout)).toBeGreaterThan(incoming > 30 ? 0.9 : 2.4);
  });

  it("spreads many neighbours over the width instead of one long column", () => {
    const { layout } = around(hub(35, 5), "vessel");
    expect(layout.width / layout.height).toBeGreaterThan(0.9);
    expect(layout.width / layout.height).toBeLessThan(2.6);
  });

  it("keeps lines off the cards around every table of a large schema", () => {
    const model = buildSchemaModel(fakeGraph(120), FAKE_SCHEMA);
    for (const name of model.tables.keys()) {
      expect(throughCards(layoutNeighbours(model, name, OPTIONS).layout), name).toEqual([]);
    }
  });
});
