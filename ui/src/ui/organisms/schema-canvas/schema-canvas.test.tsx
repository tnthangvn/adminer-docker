import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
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

const dialog = (table: string) => screen.getByRole("dialog", { name: `Relations of ${table}` });
const noDialog = () => expect(screen.queryByRole("dialog")).toBeNull();
const stageOf = (container: HTMLElement) => container.querySelector<HTMLElement>(".schema-stage")!;

function placeOf(root: HTMLElement) {
  const [, x, y, k] = /translate\((.*)px, (.*)px\) scale\((.*)\)/.exec(
    root.querySelector<HTMLElement>("[data-world]")!.style.transform,
  )!;
  return { x: Number(x), y: Number(y), k: Number(k) };
}

function startsOf(root: HTMLElement) {
  const { x, y, k } = placeOf(root);
  return [...root.querySelectorAll("[data-wire-group]")].flatMap((path) =>
    [...path.getAttribute("d")!.matchAll(/M([\d.-]+) ([\d.-]+)L/g)].slice(0, 1).map((match) => ({
      clientX: (Number(match[1]) + 1) * k + x,
      clientY: Number(match[2]) * k + y,
    })),
  );
}

function pointAtLine(root: HTMLElement, text: string) {
  const label = root.querySelector<HTMLElement>("[data-line-label]")!;
  for (const point of startsOf(root)) {
    for (const shift of [2, -2]) {
      const at = { ...point, clientX: point.clientX + shift };
      fireEvent.pointerMove(stageOf(root), at);
      act(() => void vi.advanceTimersByTime(200));
      if (label.textContent === text) return at;
    }
  }
  throw new Error(`No line says ${text}`);
}

describe("SchemaCanvas", () => {
  it("says so when the schema has no tables", () => {
    setup({ tables: [], foreignKeys: [] });
    expect(screen.getByText("There are no tables yet")).toBeTruthy();
  });

  it("offers every table as text and opens the chosen one", async () => {
    const { user, onOpenTable, container } = setup();
    await user.click(screen.getByRole("button", { name: "Table list" }));
    const list = screen.getByRole("complementary", { name: "Table list" });
    for (const { name } of GRAPH.tables) {
      expect(within(list).getByRole("button", { name: new RegExp(`^${name}\\s*\\d+ links?$`) })).toBeTruthy();
    }

    await user.click(within(list).getByRole("button", { name: /^vessel\s*2 links$/ }));
    const relations = within(dialog("vessel"));
    expect(relations.getByRole("button", { name: /n-n\s*beacon\s*via vessel_beacon/ })).toBeTruthy();
    expect(dialog("vessel").querySelectorAll("[data-wire]")).toHaveLength(2);
    expect(container.querySelectorAll("[data-wire]")).toHaveLength(2);

    await user.click(relations.getByRole("button", { name: "Data" }));
    expect(onOpenTable).toHaveBeenLastCalledWith("vessel", "data");
    await user.click(relations.getByRole("button", { name: "Structure" }));
    expect(onOpenTable).toHaveBeenLastCalledWith("vessel", "structure");
  });

  it("finds a table from the search box and names keys that leave the schema", async () => {
    const { user } = setup();
    const search = screen.getByRole("searchbox", { name: "Find a table" });
    await user.type(search, "nothing");
    expect(screen.getByText("No table matches. Try a shorter name.")).toBeTruthy();
    await user.clear(search);
    await user.type(search, "vessel_l{Enter}");
    expect(within(dialog("vessel_log")).getByText("archive.box")).toBeTruthy();
    await user.keyboard("{Escape}");
    noDialog();
    await waitFor(() => expect(document.activeElement).toBe(search));
  });

  it("moves, zooms and clears the selection from the keyboard", async () => {
    const { user, container } = setup(GRAPH, "beacon");
    await user.keyboard("{Escape}");
    noDialog();
    expect(container.querySelectorAll("[data-wire]")).toHaveLength(1);
    const stage = screen.getByRole("group", { name: "Schema diagram" });
    await waitFor(() => expect(document.activeElement).toBe(stage));

    const before = placeOf(container);
    await user.keyboard("{ArrowRight}");
    expect(placeOf(container).x).toBe(before.x - 80);
    await user.keyboard("+");
    expect(placeOf(container).k).toBeGreaterThan(before.k);
    await user.keyboard("{Enter}");
    expect(dialog("beacon")).toBeTruthy();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(document.activeElement).toBe(stage));
    await user.keyboard("{Escape}");
    expect(container.querySelectorAll("[data-wire]")).toHaveLength(0);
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
    expect(dialog("beacon")).toBeTruthy();
  });

  it("ignores a table that is not in the diagram", () => {
    setup(GRAPH, "gone");
    noDialog();
  });

  it("hides links to shared tables until asked", async () => {
    const { user, container } = setup(fakeGraph(60));
    const drawn = () =>
      [...container.querySelectorAll("[data-wire-group]")].reduce(
        (sum, path) => sum + path.getAttribute("d")!.length,
        0,
      );
    const before = drawn();
    await user.click(screen.getByRole("checkbox", { name: "Links to shared tables" }));
    expect(drawn()).toBeGreaterThan(before);
  });
});

describe("lines", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  const LINE = "vessel_beacon.beacon_id → beacon.id";

  it("lights the line under the pointer with both ends, and dims the rest", () => {
    const { container } = setup();
    pointAtLine(container, LINE);
    const stage = stageOf(container);
    expect(stage.dataset.dimming).toBe("all");
    expect("line" in stage.dataset).toBe(true);
    const lit = [...container.querySelectorAll<HTMLElement>("[data-table][data-lit]")];
    expect(lit.map((card) => card.dataset.table).toSorted()).toEqual(["beacon", "vessel_beacon"]);
    expect(lit.map((card) => card.querySelector(".schema-row[data-lit]")!.textContent).toSorted()).toEqual([
      "beacon_id→ beacon",
      "idbigint",
    ]);
    expect(container.querySelectorAll("[data-wire]")).toHaveLength(1);

    fireEvent.pointerMove(stage, { clientX: 2, clientY: 2 });
    act(() => void vi.advanceTimersByTime(200));
    expect(stage.dataset.dimming).toBeUndefined();
    expect(container.querySelectorAll("[data-wire]")).toHaveLength(0);
  });

  it("dims what a table from the address is not linked to", () => {
    const { container } = setup(GRAPH, "beacon");
    expect(stageOf(container).dataset.dimming).toBe("all");
  });

  it("keeps cards above lines and opens nothing while dragging", () => {
    const { container } = setup();
    const at = pointAtLine(container, LINE);
    const card = container.querySelector('[data-table="scrap"]')!;
    fireEvent.pointerMove(card, at);
    act(() => void vi.advanceTimersByTime(200));
    expect(container.querySelectorAll("[data-wire]")).toHaveLength(0);

    const stage = stageOf(container);
    stage.setPointerCapture = vi.fn();
    fireEvent.pointerDown(card, { pointerId: 1, clientX: 100, clientY: 100 });
    fireEvent.pointerMove(card, { pointerId: 1, clientX: 160, clientY: 100, buttons: 1 });
    fireEvent.pointerUp(card, { pointerId: 1, clientX: 160, clientY: 100 });
    fireEvent.click(card, { clientX: 160, clientY: 100 });
    noDialog();
    fireEvent.pointerDown(card, { pointerId: 1, clientX: 100, clientY: 100 });
    fireEvent.pointerUp(card, { pointerId: 1, clientX: 100, clientY: 100 });
    fireEvent.click(card, { clientX: 100, clientY: 100 });
    expect(dialog("scrap").textContent).toContain("This table has no relations");
  });

  it("opens a line in a popover that keeps it lit until Escape", () => {
    const { container } = setup();
    fireEvent.click(stageOf(container), pointAtLine(container, LINE));
    const popover = screen.getByRole("dialog", { name: "Relation" });
    expect(popover.textContent).toContain("vessel_beacon.beacon_id → beacon.id");
    expect(popover.textContent).toContain("n-1, many to one");
    expect(popover.textContent).not.toContain("n-n");
    expect(popover.textContent).toContain("vessel_beacon links beacon and vessel, many to many.");
    expect(within(popover).getByRole("button", { name: "Go to vessel on the diagram" })).toBeTruthy();
    expect(popover.textContent).toContain("vessel_beacon_beacon_id_fkey");
    expect(popover.textContent).toContain("ON DELETENO ACTIONON UPDATENO ACTION");
    expect(popover.textContent).toContain("No, every row has a value");

    fireEvent.pointerMove(stageOf(container), { clientX: 2, clientY: 2 });
    act(() => void vi.advanceTimersByTime(200));
    expect(container.querySelectorAll("[data-wire]")).toHaveLength(1);
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    noDialog();
    expect(container.querySelectorAll("[data-wire]")).toHaveLength(0);
  });

  it("goes from a line to a table on the diagram or to its relations", () => {
    const { container } = setup();
    const at = pointAtLine(container, LINE);
    const before = placeOf(container);
    fireEvent.click(stageOf(container), at);
    fireEvent.click(screen.getByRole("button", { name: "Relations of beacon" }));
    expect(dialog("beacon")).toBeTruthy();
    fireEvent.click(within(dialog("beacon")).getByRole("button", { name: "Close" }));
    noDialog();
    expect(placeOf(container)).toEqual(before);

    fireEvent.click(stageOf(container), at);
    fireEvent.click(screen.getByRole("button", { name: "Go to beacon on the diagram" }));
    noDialog();
    expect(container.querySelector('[data-emphasis="selected"]')!.getAttribute("data-table")).toBe("beacon");
  });

  it("offers a list where several relations share a piece", () => {
    const names = ["cargo", "crew", "log"];
    const { container } = setup({
      tables: [table("vessel"), ...names.map((name) => table(name, [column("vessel_id")]))],
      foreignKeys: names.map((name) => foreignKey(name, ["vessel_id"], "vessel")),
    });
    const { x, y, k } = placeOf(container);
    const trunk = container.querySelector(".schema-trunk")!.getAttribute("d")!;
    const [, trunkX, trunkY] = /M([\d.-]+) ([\d.-]+)L/.exec(trunk)!;
    const point = [4, -4]
      .map((shift) => ({ clientX: (Number(trunkX) + shift) * k + x, clientY: Number(trunkY) * k + y }))
      .find((at) => {
        fireEvent.click(stageOf(container), at);
        return screen.queryByRole("dialog", { name: "Choose a relation" });
      });
    expect(point).toBeTruthy();
    const list = within(screen.getByRole("dialog", { name: "Choose a relation" }));
    const choices = list.getAllByRole("button");
    expect(choices.length).toBeGreaterThan(1);
    expect(container.querySelectorAll("[data-wire]")).toHaveLength(choices.length);
    fireEvent.click(choices[0]!);
    expect(container.querySelectorAll("[data-wire]")).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Back to the list" }));
    expect(container.querySelectorAll("[data-wire]")).toHaveLength(choices.length);
  });
});

describe("relations of a table", () => {
  const open = async () => {
    const setUp = setup();
    await setUp.user.click(setUp.container.querySelector('[data-table="vessel"]')!);
    return setUp;
  };
  const cardsIn = (table: string) =>
    [...dialog(table).querySelectorAll<HTMLElement>("[data-table]")].map((card) => card.dataset.table).toSorted();

  it("shows only the table and its direct neighbours, and counts them", async () => {
    await open();
    expect(cardsIn("vessel")).toEqual(["vessel", "vessel_beacon", "vessel_log"]);
    expect(screen.getByRole("dialog").textContent).toContain("2 tables point to it, it points to 0 tables");
  });

  it("walks to a neighbour and back", async () => {
    const { user, container } = await open();
    const before = placeOf(container);
    await user.click(dialog("vessel").querySelector('[data-table="vessel_beacon"]')!);
    expect(cardsIn("vessel_beacon")).toEqual(["beacon", "vessel", "vessel_beacon"]);
    expect(document.activeElement!.textContent).toBe("Relations of vessel_beacon");
    await user.click(within(dialog("vessel_beacon")).getByRole("button", { name: /n-1\s*beacon\s*beacon_id/ }));
    const path = within(dialog("beacon")).getByRole("navigation", { name: "Path walked" });
    expect(
      within(path)
        .getAllByRole("listitem")
        .map((item) => item.textContent?.replace("›", "")),
    ).toEqual(["vessel", "vessel_beacon", "beacon"]);
    await user.click(screen.getByRole("button", { name: "Back to vessel_beacon" }));
    await user.click(within(dialog("vessel_beacon")).getByRole("button", { name: "vessel" }));
    expect(screen.queryByRole("navigation", { name: "Path walked" })).toBeNull();
    await user.click(within(dialog("vessel")).getByRole("button", { name: "Close" }));
    expect(placeOf(container)).toEqual(before);
  });

  it("opens a relation from the list, over the dialog", async () => {
    const { user } = await open();
    const about = screen.getByRole("button", { name: "About vessel_log.vessel_id → vessel.id" });
    await user.click(about);
    expect(screen.getByRole("dialog", { name: "Relation" }).textContent).toContain("n-1, many to one");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: "Relation" })).toBeNull();
    expect(dialog("vessel")).toBeTruthy();
    await waitFor(() => expect(document.activeElement).toBe(about));
  });

  it("uses the colours of the big diagram", async () => {
    const { container } = await open();
    const coloursIn = (root: ParentNode) =>
      Object.fromEntries(
        [...root.querySelectorAll<SVGElement>("[data-wire]")].map((wire) => [
          wire.dataset.wire,
          wire.style.getPropertyValue("--line"),
        ]),
      );
    const small = coloursIn(dialog("vessel"));
    expect(new Set(Object.values(small)).size).toBe(2);
    fireEvent.click(within(dialog("vessel")).getByRole("button", { name: "Show on the big diagram" }));
    noDialog();
    expect(coloursIn(container)).toEqual(small);
  });

  it("shows every column of the middle table on request", async () => {
    const { user } = await open();
    await user.click(dialog("vessel").querySelector('[data-table="vessel_log"]')!);
    expect(within(dialog("vessel_log")).queryByRole("button", { name: "All columns of this table" })).toBeNull();
  });
});
