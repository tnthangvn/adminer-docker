import { expect, test } from "vitest";
import type { Table } from "@/client/api/generated/model";
import { FAKE_SCHEMA, foreignKey, table } from "@/client/schema-layout/fake-graph";
import { groupTableList } from "@/client/table-groups";

const listed = (name: string, kind: Table["kind"] = "table"): Table => ({ name, kind });
const graph = {
  tables: [table("order"), table("order_line"), table("order_note"), table("setting")],
  foreignKeys: [foreignKey("order_line", ["order_id"], "order"), foreignKey("order_note", ["order_id"], "order")],
};

test("counts the listed tables of each group and puts views with the unlinked ones", () => {
  const tables = [listed("order"), listed("order_line"), listed("order_note"), listed("setting")];
  const { groups, groupOf } = groupTableList([...tables, listed("order_total", "view")], graph, FAKE_SCHEMA);
  expect(groups).toEqual([
    { key: "order", name: "order", size: 3 },
    { key: "", name: null, size: 2 },
  ]);
  expect(groupOf.get("order_line")?.key).toBe("order");
  expect(groupOf.get("order_total")?.key).toBe("");
});

test("leaves out tables that are no longer in the list", () => {
  const { groups } = groupTableList([listed("order"), listed("order_line")], graph, FAKE_SCHEMA);
  expect(groups).toEqual([{ key: "order", name: "order", size: 2 }]);
});
