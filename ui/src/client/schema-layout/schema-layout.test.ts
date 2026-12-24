import { describe, expect, it } from "vitest";
import { column, FAKE_SCHEMA, fakeGraph, foreignKey, table } from "@/client/schema-layout/fake-graph";
import { groupTables } from "@/client/schema-layout/groups";
import { type SchemaLayout, layoutSchema } from "@/client/schema-layout/layout";
import { buildSchemaModel, type SchemaGraph } from "@/client/schema-layout/model";

const WIDE = { allColumns: false, aspect: 1.9 };

function arrange(graph: SchemaGraph, options = WIDE) {
  const model = buildSchemaModel(graph, FAKE_SCHEMA);
  const groups = groupTables(model);
  return { model, groups, layout: layoutSchema(model, groups, options) };
}

function sharedStretches({ wires }: SchemaLayout): string[] {
  const lines = new Map<string, { parent: string; from: number; to: number }[]>();
  for (const { link, points } of wires) {
    points.slice(1).forEach(([x, y], i) => {
      const [px, py] = points[i]!;
      const upright = x === px;
      const key = upright ? `x${x.toFixed(2)}` : `y${y.toFixed(2)}`;
      const [a, b] = upright ? [py, y] : [px, x];
      const line = lines.get(key) ?? [];
      line.push({ parent: link.to, from: Math.min(a, b), to: Math.max(a, b) });
      lines.set(key, line);
    });
  }
  return [...lines].flatMap(([key, parts]) => {
    parts.sort((a, b) => a.from - b.from);
    return parts.flatMap((part, i) =>
      parts
        .slice(i + 1)
        .filter((other) => other.parent !== part.parent && other.from < part.to - 0.5)
        .map((other) => `${key}: ${part.parent} / ${other.parent}`),
    );
  });
}

function wiresThroughCards({ wires, cards }: SchemaLayout): string[] {
  const boxes = [...cards.values()];
  return wires.flatMap(({ link, points }) =>
    points.slice(1).flatMap(([x, y], i) => {
      const [px, py] = points[i]!;
      const [left, right, top, bottom] = [Math.min(x, px), Math.max(x, px), Math.min(y, py), Math.max(y, py)];
      return boxes
        .filter((box) => left < box.x + box.width && right > box.x && top < box.y + box.height && bottom > box.y)
        .map((box) => `${link.id} ${box.name}`);
    }),
  );
}

function closestCards({ cards }: SchemaLayout): number {
  const boxes = [...cards.values()];
  let closest = Infinity;
  boxes.forEach((a, i) => {
    for (const b of boxes.slice(i + 1)) {
      const dx = Math.max(a.x - b.x - b.width, b.x - a.x - a.width);
      const dy = Math.max(a.y - b.y - b.height, b.y - a.y - a.height);
      closest = Math.min(closest, Math.max(dx, dy));
    }
  });
  return closest;
}

describe("buildSchemaModel", () => {
  it("tells one-to-one, one-to-many and join tables apart", () => {
    const { tables, links } = buildSchemaModel(
      {
        tables: [
          table("vessel"),
          table("beacon"),
          table("vessel_permit", [column("vessel_id")]),
          table("vessel_log", [column("vessel_id")]),
          {
            name: "vessel_beacon",
            kind: "table",
            columns: [
              column("vessel_id", "bigint", { primaryKey: true }),
              column("beacon_id", "bigint", { primaryKey: true }),
            ],
          },
          table("vessel_swap", [column("from_id"), column("to_id"), column("made_at", "timestamptz")]),
          table("vessel_sale", [column("vessel_id"), column("beacon_id"), column("price", "numeric(12,2)")]),
        ],
        foreignKeys: [
          foreignKey("vessel_permit", ["vessel_id"], "vessel", { unique: true }),
          foreignKey("vessel_log", ["vessel_id"], "vessel"),
          foreignKey("vessel_beacon", ["vessel_id"], "vessel"),
          foreignKey("vessel_beacon", ["beacon_id"], "beacon"),
          foreignKey("vessel_swap", ["from_id"], "vessel"),
          foreignKey("vessel_swap", ["to_id"], "vessel"),
          foreignKey("vessel_sale", ["vessel_id"], "vessel"),
          foreignKey("vessel_sale", ["beacon_id"], "beacon"),
        ],
      },
      FAKE_SCHEMA,
    );
    const link = (from: string) => links.find((item) => item.from === from);

    expect(link("vessel_permit")).toMatchObject({ unique: true, viaJoinTable: false });
    expect(link("vessel_log")).toMatchObject({ unique: false, viaJoinTable: false });
    expect(link("vessel_beacon")).toMatchObject({ unique: false, viaJoinTable: true });
    expect(tables.get("vessel_beacon")?.joins).toEqual(["beacon", "vessel"]);
    expect(tables.get("vessel_swap")?.joins).toEqual(["vessel", "vessel"]);
    expect(tables.get("vessel_sale")?.joins).toBeNull();
  });

  it("does not link a key that points to another schema, even when the table name exists here", () => {
    const { tables, links } = buildSchemaModel(
      {
        tables: [table("vessel"), table("crate", [column("vessel_id")])],
        foreignKeys: [foreignKey("crate", ["vessel_id"], "vessel", { referencedSchema: "archive" })],
      },
      FAKE_SCHEMA,
    );
    expect(links).toEqual([]);
    expect(tables.get("crate")?.outside).toHaveLength(1);
  });
});

describe("groupTables", () => {
  it("keeps linked tables together, names the group and puts unlinked tables last", () => {
    const { groups } = arrange({
      tables: ["vessel", "vessel_log", "vessel_note", "orchard", "orchard_row", "scrap"].map((name) =>
        table(name, [column("parent_id")]),
      ),
      foreignKeys: [
        foreignKey("vessel_log", ["parent_id"], "vessel"),
        foreignKey("vessel_note", ["parent_id"], "vessel"),
        foreignKey("orchard_row", ["parent_id"], "orchard"),
        foreignKey("scrap", ["parent_id"], "scrap"),
      ],
    });
    expect(groups).toEqual([
      { key: "vessel", name: "vessel", tables: ["vessel", "vessel_log", "vessel_note"] },
      { key: "orchard", name: "orchard", tables: ["orchard", "orchard_row"] },
      { key: "", name: null, tables: ["scrap"] },
    ]);
  });

  it("ignores a prefix that every table shares", () => {
    const { groups } = arrange({
      tables: ["a", "b"].flatMap((_, side) =>
        ["", "_log", "_note", "_part", "_view"].map((end) =>
          table(`app_${side ? "orchard" : "vessel"}${end}`, [column("parent_id")]),
        ),
      ),
      foreignKeys: ["vessel", "orchard"].flatMap((head) =>
        ["_log", "_note", "_part", "_view"].map((end) => foreignKey(`app_${head}${end}`, ["parent_id"], `app_${head}`)),
      ),
    });
    expect(groups.map(({ name }) => name).toSorted()).toEqual(["orchard", "vessel"]);
  });

  it.each([40, 300, 1000])("puts every one of %i tables in exactly one group with a distinct name", (count) => {
    const { groups } = arrange(fakeGraph(count));
    expect(groups.flatMap(({ tables }) => tables)).toHaveLength(count);
    expect(new Set(groups.flatMap(({ tables }) => tables)).size).toBe(count);
    expect(new Set(groups.map(({ key }) => key)).size).toBe(groups.length);
    expect(new Set(groups.map(({ name }) => name)).size).toBe(groups.length);
  });

  it("splits up a table that everything points to", () => {
    const names = Array.from({ length: 90 }, (_, i) => `part${i}`);
    const { groups } = arrange({
      tables: [table("harbor"), ...names.map((name) => table(name, [column("harbor_id")]))],
      foreignKeys: names.map((name) => foreignKey(name, ["harbor_id"], "harbor")),
    });
    expect(groups.length).toBeGreaterThan(2);
    expect(Math.max(...groups.map(({ tables }) => tables.length))).toBeLessThanOrEqual(32);
  });
});

describe("layoutSchema", () => {
  it("handles an empty schema and a single table", () => {
    expect(arrange({ tables: [], foreignKeys: [] }).layout).toMatchObject({ width: 0, height: 0, wires: [] });
    const { layout } = arrange({ tables: [table("vessel")], foreignKeys: [] });
    expect(layout.cards.size).toBe(1);
    expect(layout.width).toBeGreaterThan(0);
  });

  it("draws a self reference as a loop beside the card", () => {
    const { layout } = arrange({
      tables: [table("crate", [column("parent_id")])],
      foreignKeys: [foreignKey("crate", ["parent_id"], "crate")],
    });
    const [wire] = layout.wires;
    expect(wire?.start.side).toBe(wire?.end.side);
    expect(wire?.start.y).not.toBe(wire?.end.y);
    expect(wiresThroughCards(layout)).toEqual([]);
  });

  it("draws one wire for a key with several columns", () => {
    const { layout } = arrange({
      tables: [table("berth", [column("dock")]), table("stay", [column("dock"), column("berth_id")])],
      foreignKeys: [foreignKey("stay", ["dock", "berth_id"], "berth")],
    });
    expect(layout.wires).toHaveLength(1);
    expect(layout.wires[0]?.link.columns).toEqual(["dock", "berth_id"]);
  });

  it("gives the same picture whatever order the tables and keys arrive in", () => {
    const graph = fakeGraph(120);
    const shuffled = { tables: graph.tables.toReversed(), foreignKeys: graph.foreignKeys.toReversed() };
    expect(arrange(shuffled).layout).toEqual(arrange(graph).layout);
  });

  it.each([
    ["keys only, wide", 300, WIDE],
    ["keys only, tall", 300, { allColumns: false, aspect: 0.65 }],
    ["a thousand tables", 1000, WIDE],
    ["all columns", 120, { allColumns: true, aspect: 1.9 }],
  ])("keeps wires apart, off the cards, and cards well spaced: %s", (_, count, options) => {
    const { layout, model } = arrange(fakeGraph(count), options);
    expect(layout.wires).toHaveLength(model.links.length);
    expect(sharedStretches(layout)).toEqual([]);
    expect(wiresThroughCards(layout)).toEqual([]);
    expect(closestCards(layout)).toBeGreaterThanOrEqual(35);
  });

  it.each([
    [300, 1000],
    [1000, 3000],
  ])("arranges %i tables within %i ms", (count, limit) => {
    const graph = fakeGraph(count);
    const start = performance.now();
    arrange(graph);
    expect(performance.now() - start).toBeLessThan(limit);
  });
});
