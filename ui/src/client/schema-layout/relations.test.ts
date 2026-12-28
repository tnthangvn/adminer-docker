import { describe, expect, it } from "vitest";
import { column, FAKE_SCHEMA, foreignKey, table } from "@/client/schema-layout/fake-graph";
import { buildSchemaModel, type SchemaColumn, type SchemaForeignKey } from "@/client/schema-layout/model";
import { describeLink, describeRelations, joinOf, kindOf, linkLabel } from "@/client/schema-layout/relations";

const model = buildSchemaModel(
  {
    tables: [
      table("vessel"),
      table("beacon"),
      table("vessel_permit", [column("vessel_id")]),
      table("vessel_log", [column("vessel_id"), column("box_id")]),
      {
        name: "vessel_beacon",
        kind: "table",
        columns: [
          column("vessel_id", "bigint", { primaryKey: true }),
          column("beacon_id", "bigint", { primaryKey: true }),
        ],
      },
    ],
    foreignKeys: [
      foreignKey("vessel_permit", ["vessel_id"], "vessel", { unique: true }),
      foreignKey("vessel_log", ["vessel_id"], "vessel"),
      foreignKey("vessel_log", ["box_id"], "box", { referencedSchema: "archive" }),
      foreignKey("vessel_beacon", ["vessel_id"], "vessel"),
      foreignKey("vessel_beacon", ["beacon_id"], "beacon"),
    ],
  },
  FAKE_SCHEMA,
);

it("describes each side of a link, and many-to-many through the join table", () => {
  const vessel = describeRelations(model, "vessel");
  expect(vessel.referencedBy.map(({ table: name, kind }) => [name, kind])).toEqual([
    ["vessel_beacon", "1-n"],
    ["vessel_log", "1-n"],
    ["vessel_permit", "1-1"],
  ]);
  expect(vessel.manyToMany).toEqual([{ id: "vessel_beacon", table: "beacon", kind: "n-n", via: "vessel_beacon" }]);

  const log = describeRelations(model, "vessel_log");
  expect(log.references).toMatchObject([{ table: "vessel", kind: "n-1", via: "vessel_id" }]);
  expect(log.outside).toMatchObject([{ schema: "archive", table: "box", via: "box_id" }]);
});

it("describes a relation with its columns in key order", () => {
  const composite = buildSchemaModel(
    {
      tables: [
        table("berth", [column("dock", "text"), column("slot")]),
        table("booking", [column("slot_no"), column("dock_code", "text", { nullable: true })]),
      ],
      foreignKeys: [
        foreignKey("booking", ["dock_code", "slot_no"], "berth", { referencedColumns: ["dock", "slot"] }),
        foreignKey("berth", ["id"], "berth", { unique: true }),
      ],
    },
    FAKE_SCHEMA,
  );
  const [own, booking] = composite.links;
  expect(describeLink(composite, booking!)).toEqual({
    kind: "n-1",
    join: null,
    pairs: [
      { from: "dock_code", to: "dock" },
      { from: "slot_no", to: "slot" },
    ],
    optional: ["dock_code"],
  });
  expect(linkLabel(booking!)).toBe("booking.(dock_code, slot_no) → berth.(dock, slot)");
  expect(linkLabel(own!)).toBe("berth.id → berth.id");
  expect(describeLink(composite, own!)).toMatchObject({ kind: "1-1", optional: [] });
});

describe("one foreign key of a table that links two others", () => {
  const key = (name: string) => column(name, "bigint", { primaryKey: true });
  const kinds = (columns: SchemaColumn[], keys: SchemaForeignKey[]) => {
    const linked = buildSchemaModel(
      { tables: [table("vessel"), table("beacon"), { name: "pair", kind: "table", columns }], foreignKeys: keys },
      FAKE_SCHEMA,
    );
    const joinTable = describeRelations(linked, "pair");
    for (const link of linked.links) {
      expect(describeLink(linked, link).kind).toBe(kindOf(link));
      expect(joinTable.references.find(({ id }) => id === link.id)?.kind).toBe(kindOf(link));
      const fromParent = describeRelations(linked, link.to).referencedBy.find(({ id }) => id === link.id);
      expect(fromParent?.kind).toBe([...kindOf(link)].toReversed().join(""));
    }
    return {
      lines: linked.links.map((link) => [link.columns.join(), kindOf(link), joinOf(linked, link)?.other ?? null]),
      ofVessel: describeRelations(linked, "vessel").manyToMany.map(({ table: name, via }) => [name, via]),
    };
  };
  const toVessel = foreignKey("pair", ["vessel_id"], "vessel");
  const toBeacon = foreignKey("pair", ["beacon_id"], "beacon");
  const joined = {
    lines: [
      ["beacon_id", "n-1", "vessel"],
      ["vessel_id", "n-1", "beacon"],
    ],
    ofVessel: [["beacon", "pair"]],
  };

  it("is n-1 in a plain join table, which makes its parents n-n", () => {
    expect(kinds([key("vessel_id"), key("beacon_id")], [toVessel, toBeacon])).toEqual(joined);
  });

  it("is n-1 in a join table with its own id", () => {
    expect(kinds([key("id"), column("vessel_id"), column("beacon_id")], [toVessel, toBeacon])).toEqual(joined);
  });

  it("is n-1 without any n-n when the table has columns of its own", () => {
    const columns = [key("id"), column("vessel_id"), column("beacon_id"), column("price", "numeric(12,2)")];
    expect(kinds(columns, [toVessel, toBeacon])).toEqual({
      lines: [
        ["beacon_id", "n-1", null],
        ["vessel_id", "n-1", null],
      ],
      ofVessel: [],
    });
  });

  it("is n-1 when both keys point to the same table, which is n-n with itself", () => {
    const keys = [foreignKey("pair", ["from_id"], "vessel"), foreignKey("pair", ["to_id"], "vessel")];
    expect(kinds([key("from_id"), key("to_id")], keys)).toEqual({
      lines: [
        ["from_id", "n-1", "vessel"],
        ["to_id", "n-1", "vessel"],
      ],
      ofVessel: [["vessel", "pair"]],
    });
  });

  it("is 1-1 when its columns are unique, and then nothing is n-n", () => {
    const unique = foreignKey("pair", ["vessel_id"], "vessel", { unique: true });
    expect(kinds([key("id"), column("vessel_id"), column("beacon_id")], [unique, toBeacon])).toEqual({
      lines: [
        ["beacon_id", "n-1", null],
        ["vessel_id", "1-1", null],
      ],
      ofVessel: [],
    });
  });

  it("does not take a third key to one of the parents for a part of the n-n", () => {
    const columns = [key("vessel_id"), key("beacon_id"), column("spare_id")];
    const spare = foreignKey("pair", ["spare_id"], "beacon");
    expect(kinds(columns, [toVessel, toBeacon, spare]).lines).toEqual([
      ["beacon_id", "n-1", "vessel"],
      ["spare_id", "n-1", null],
      ["vessel_id", "n-1", "beacon"],
    ]);
  });
});
