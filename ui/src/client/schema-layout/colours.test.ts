import { describe, expect, it } from "vitest";
import { colourLinks, LINE_COLOURS, sideBySide } from "@/client/schema-layout/colours";
import { column, FAKE_SCHEMA, fakeGraph, foreignKey, table } from "@/client/schema-layout/fake-graph";
import { groupTables } from "@/client/schema-layout/groups";
import { layoutSchema } from "@/client/schema-layout/layout";
import { buildSchemaModel, type SchemaGraph, type SchemaLink, type TableNode } from "@/client/schema-layout/model";

function colour(graph: SchemaGraph) {
  const model = buildSchemaModel(graph, FAKE_SCHEMA);
  const { wires } = layoutSchema(model, groupTables(model), { allColumns: false, aspect: 1.9 });
  return { model, wires, colours: colourLinks(model, wires) };
}

const linksOf = ({ incoming, outgoing, name }: TableNode): SchemaLink[] => [
  ...incoming,
  ...outgoing.filter((link) => link.to !== name),
];

function star(count: number): SchemaGraph {
  const names = Array.from({ length: count }, (_, i) => `note_${String(i).padStart(2, "0")}`);
  return {
    tables: [table("vessel"), ...names.map((name) => table(name, [column("vessel_id")]))],
    foreignKeys: names.map((name) => foreignKey(name, ["vessel_id"], "vessel")),
  };
}

describe("colourLinks", () => {
  it.each([20, 60, 120, 300])("gives the links of a table different colours among %i tables", (count) => {
    const { model, colours } = colour(fakeGraph(count));
    expect(colours.size).toBe(model.links.length);
    for (const node of model.tables.values()) {
      const links = linksOf(node);
      if (links.length > LINE_COLOURS) continue;
      expect(new Set(links.map(({ id }) => colours.get(id))).size, node.name).toBe(links.length);
    }
  });

  it("repeats a colour only when it must, and far apart", () => {
    const { model, colours } = colour(star(35));
    const row = linksOf(model.tables.get("vessel")!).map(({ id }) => colours.get(id));
    expect(new Set(row).size).toBe(LINE_COLOURS);
    row.forEach((one, i) => {
      const again = row.indexOf(one, i + 1);
      if (again >= 0) expect(again - i).toBeGreaterThanOrEqual(LINE_COLOURS - 3);
    });
    expect(new Set(colour(star(12)).colours.values()).size).toBe(12);
  });

  it("keeps lines that run side by side apart", () => {
    const { wires, colours } = colour(fakeGraph(120));
    const pairs = [...sideBySide(wires)].flatMap(([a, others]) => [...others.keys()].map((b) => [a, b] as const));
    const parents = new Map(wires.map(({ link }) => [link.id, link.to]));
    const apart = pairs.filter(([a, b]) => parents.get(a) !== parents.get(b));
    const alike = apart.filter(([a, b]) => colours.get(a) === colours.get(b));
    expect(apart.length).toBeGreaterThan(50);
    expect(alike.length / apart.length).toBeLessThan(0.02);
  });

  it("gives a table with few links colours that are easy to tell apart", () => {
    const { model, colours } = colour(fakeGraph(120));
    const wheel = [0, 6, 2, 9, 4, 7, 1, 11, 5, 3, 8, 10];
    const few = [...model.tables.values()].map(linksOf).filter((links) => links.length === 2);
    const similar = few.filter((links) => {
      const [a, b] = links.map(({ id }) => wheel.indexOf(colours.get(id)!)) as [number, number];
      return [1, LINE_COLOURS - 1].includes(Math.abs(a - b));
    });
    expect(few.length).toBeGreaterThan(10);
    expect(similar.length / few.length).toBeLessThan(0.1);
  });

  it("always answers the same", () => {
    expect([...colour(fakeGraph(60)).colours]).toEqual([...colour(fakeGraph(60)).colours]);
  });
});
