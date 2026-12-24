import { expect, it } from "vitest";
import { column, FAKE_SCHEMA, foreignKey, table } from "@/client/schema-layout/fake-graph";
import { buildSchemaModel } from "@/client/schema-layout/model";
import { describeRelations, relatedTables } from "@/client/schema-layout/relations";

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

it("lists a table together with the tables one link away", () => {
  expect([...relatedTables(model, ["beacon", null])].toSorted()).toEqual(["beacon", "vessel_beacon"]);
});
