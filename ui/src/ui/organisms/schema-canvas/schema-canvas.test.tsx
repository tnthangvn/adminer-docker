import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import "@/client/i18n";
import { column, FAKE_SCHEMA, fakeGraph, foreignKey, table } from "@/client/schema-layout/fake-graph";
import type { SchemaGraph } from "@/client/schema-layout/model";
import { SchemaCanvas } from "@/ui/organisms/schema-canvas/schema-canvas";

const GRAPH: SchemaGraph = {
  tables: [
    table("vessel"),
    table("beacon"),
    table("vessel_log", [column("vessel_id"), column("box_id")]),
    {
      name: "vessel_beacon",
      kind: "table",
      columns: [
        column("vessel_id", "bigint", { primaryKey: true }),
        column("beacon_id", "bigint", { primaryKey: true }),
      ],
    },
    table("scrap"),
  ],
  foreignKeys: [
    foreignKey("vessel_log", ["vessel_id"], "vessel"),
    foreignKey("vessel_log", ["box_id"], "box", { referencedSchema: "archive" }),
    foreignKey("vessel_beacon", ["vessel_id"], "vessel"),
    foreignKey("vessel_beacon", ["beacon_id"], "beacon"),
  ],
};

beforeAll(() => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      disconnect() {}
    },
  );
});

beforeEach(() => localStorage.clear());

function setup(graph = GRAPH, initialTable?: string) {
  const onOpenTable = vi.fn();
  const { container, unmount } = render(
    <SchemaCanvas
      graph={graph}
      schema={FAKE_SCHEMA}
      viewName="here/port"
      initialTable={initialTable}
      onOpenTable={onOpenTable}
    />,
  );
  return { user: userEvent.setup(), onOpenTable, container, unmount };
}

const details = () => screen.getByRole("complementary", { name: "Table details" });

describe("SchemaCanvas", () => {
  it("says so when the schema has no tables", () => {
    setup({ tables: [], foreignKeys: [] });
    expect(screen.getByText("This schema has no tables yet")).toBeTruthy();
  });

  it("offers every table as text and opens the chosen one", async () => {
    const { user, onOpenTable, container } = setup();
    await user.click(screen.getByRole("button", { name: "Table list" }));
    const list = screen.getByRole("complementary", { name: "Table list" });
    for (const { name } of GRAPH.tables) {
      expect(within(list).getByRole("button", { name: new RegExp(`^${name}\\s*\\d+ links?$`) })).toBeTruthy();
    }

    await user.click(within(list).getByRole("button", { name: /^vessel\s*2 links$/ }));
    expect(within(details()).getByRole("button", { name: /n-n\s*beacon\s*via vessel_beacon/ })).toBeTruthy();
    expect(container.querySelectorAll("[data-wire]")).toHaveLength(2);

    await user.click(within(details()).getByRole("button", { name: "Data" }));
    expect(onOpenTable).toHaveBeenLastCalledWith("vessel", "data");
    await user.click(within(details()).getByRole("button", { name: "Structure" }));
    expect(onOpenTable).toHaveBeenLastCalledWith("vessel", "structure");
  });

  it("finds a table from the search box and names keys that leave the schema", async () => {
    const { user } = setup();
    const search = screen.getByRole("searchbox", { name: "Find a table" });
    await user.type(search, "nothing");
    expect(screen.getByText("No table matches. Try a shorter name.")).toBeTruthy();
    await user.clear(search);
    await user.type(search, "vessel_l{Enter}");
    expect(within(details()).getByRole("heading", { name: "vessel_log" })).toBeTruthy();
    expect(within(details()).getByText("archive.box")).toBeTruthy();
  });

  it("moves, zooms and clears the selection from the keyboard", async () => {
    const { user, container } = setup();
    const world = container.querySelector<HTMLElement>("[data-world]")!;
    await user.click(container.querySelector('[data-table="beacon"]')!);
    expect(details()).toBeTruthy();

    screen.getByRole("group", { name: "Schema diagram" }).focus();
    const before = world.style.transform;
    await user.keyboard("{ArrowRight}");
    const moved = world.style.transform;
    expect(moved).not.toBe(before);
    await user.keyboard("+");
    expect(world.style.transform).not.toBe(moved);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("complementary", { name: "Table details" })).toBeNull();
  });

  it("comes back to the same place, zoom and columns", async () => {
    const first = setup();
    const placeIn = (container: HTMLElement) => container.querySelector<HTMLElement>("[data-world]")!.style.transform;
    const untouched = placeIn(first.container);
    await first.user.click(screen.getByRole("button", { name: "All columns" }));
    await first.user.click(screen.getAllByRole("button", { name: "Zoom in" })[0]!);
    const left = placeIn(first.container);
    expect(left).not.toBe(untouched);
    first.unmount();

    const second = setup();
    expect(placeIn(second.container)).toBe(left);
    expect(screen.getByRole("button", { name: "All columns" }).getAttribute("aria-pressed")).toBe("true");
    second.unmount();

    const grown = setup({ ...GRAPH, tables: [...GRAPH.tables, table("crane"), table("winch"), table("rope")] });
    expect(placeIn(grown.container)).not.toBe(left);
  });

  it("opens on the table it was asked for", () => {
    setup(GRAPH, "beacon");
    expect(within(details()).getByRole("heading", { name: "beacon" })).toBeTruthy();
  });

  it("ignores a table that is not in the diagram", () => {
    setup(GRAPH, "gone");
    expect(screen.queryByRole("complementary", { name: "Table details" })).toBeNull();
  });

  it("hides links to shared tables until asked", async () => {
    const { user, container } = setup(fakeGraph(60));
    const bundles = () => container.querySelectorAll("[data-wire-bundle]").length;
    const before = bundles();
    await user.click(screen.getByRole("checkbox", { name: "Links to shared tables" }));
    expect(bundles()).toBeGreaterThan(before);
  });
});
