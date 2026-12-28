import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ExportScope } from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";
import { ExportForm, type ExportFormProps } from "@/ui/organisms/export-form/export-form";
import type { ExportTable } from "@/ui/organisms/export-form/export-request";

const TABLES: ExportTable[] = [
  { name: "vessel", kind: "table" },
  { name: "cargo", kind: "partitionedTable" },
  { name: "open_cargo", kind: "view" },
];

function setup(props: Partial<ExportFormProps> = {}) {
  const onExport = vi.fn();
  const onCancel = vi.fn();
  const onEdit = vi.fn();
  render(
    <ExportForm
      schema="public"
      place="public"
      database="shop"
      hasSchemas
      tables={TABLES}
      status={{ state: "idle" }}
      onExport={onExport}
      onCancel={onCancel}
      onEdit={onEdit}
      {...props}
    />,
  );
  return { user: userEvent.setup(), onExport, onCancel, onEdit };
}

const start = () => screen.getByRole<HTMLButtonElement>("button", { name: "Export" });

describe("ExportForm", () => {
  it("exports the whole schema by default", async () => {
    const { user, onExport } = setup();
    expect(screen.queryByRole("searchbox")).toBeNull();
    await user.click(start());
    const rest = { format: "sql", gzip: false, dropExisting: false };
    expect(onExport).toHaveBeenLastCalledWith({ scope: { schema: "public", everything: true }, ...rest });

    await user.click(screen.getByRole("checkbox", { name: "Compress with gzip" }));
    await user.click(screen.getByRole("button", { name: "JSON" }));
    expect(screen.getByText("The tables come as one .zip file.")).toBeTruthy();
    await user.click(start());
    expect(onExport).toHaveBeenLastCalledWith(expect.objectContaining({ format: "json", gzip: false }));
  });

  it("exports the chosen tables, without data for a view", async () => {
    const { user, onExport } = setup();
    await user.click(screen.getByRole("button", { name: "Chosen tables" }));
    await user.click(start());
    expect(onExport).toHaveBeenCalledExactlyOnceWith({
      scope: {
        schema: "public",
        tables: [
          { name: "vessel", structure: true, data: true },
          { name: "cargo", structure: true, data: true },
          { name: "open_cargo", structure: true, data: false },
        ],
      },
      format: "sql",
      gzip: false,
      dropExisting: false,
    });
  });

  it("exports only data in the other formats, as a zip when there are several tables", async () => {
    const { user, onExport } = setup();
    await user.click(screen.getByRole("button", { name: "Chosen tables" }));
    await user.click(screen.getByRole("checkbox", { name: "Compress with gzip" }));
    await user.click(screen.getByRole("checkbox", { name: /Drop existing/ }));
    await user.click(screen.getByRole("button", { name: "CSV" }));
    expect(screen.queryByRole("checkbox", { name: /Structure/ })).toBeNull();
    expect(screen.queryByRole("checkbox", { name: /Drop existing/ })).toBeNull();
    expect(screen.getByText("Several tables come as one .zip file.")).toBeTruthy();
    await user.click(start());
    expect(onExport).toHaveBeenLastCalledWith(
      expect.objectContaining({ format: "csv", gzip: false, dropExisting: false }),
    );

    await user.click(screen.getByRole("checkbox", { name: "Data of cargo" }));
    await user.click(screen.getByRole("checkbox", { name: "Data of open_cargo" }));
    await user.click(start());
    expect(onExport).toHaveBeenLastCalledWith(
      expect.objectContaining({
        gzip: true,
        scope: { schema: "public", tables: [{ name: "vessel", structure: false, data: true }] },
      }),
    );
  });

  it("offers a dump only where one can be made, of the whole database first", async () => {
    setup();
    expect(screen.queryByRole("button", { name: "DUMP" })).toBeNull();
    cleanup();

    const dumpNotes = vi.fn((scope: ExportScope) => <p>notes for {JSON.stringify(scope)}</p>);
    const { user, onExport } = setup({ dumpNotes });
    expect(screen.queryByRole("button", { name: "Whole database" })).toBeNull();
    await user.click(screen.getByRole("checkbox", { name: "Compress with gzip" }));
    expect(dumpNotes).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "DUMP" }));
    expect(screen.getByRole("button", { name: "Whole database" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(dumpNotes).toHaveBeenLastCalledWith({ schema: "public", wholeDatabase: true });
    await user.click(start());
    const rest = { format: "dump", gzip: false, dropExisting: false };
    expect(onExport).toHaveBeenLastCalledWith({ scope: { schema: "public", wholeDatabase: true }, ...rest });

    await user.click(screen.getByRole("button", { name: "Whole schema" }));
    await user.click(start());
    expect(onExport).toHaveBeenLastCalledWith({ scope: { schema: "public", everything: true }, ...rest });

    await user.click(screen.getByRole("button", { name: "Chosen tables" }));
    await user.click(screen.getByRole("checkbox", { name: "Data of cargo" }));
    expect(screen.queryByRole("checkbox", { name: "Data of open_cargo" })).toBeNull();
    await user.click(start());
    const tables = [
      { name: "vessel", structure: true, data: true },
      { name: "cargo", structure: true, data: false },
      { name: "open_cargo", structure: true, data: false },
    ];
    expect(onExport).toHaveBeenLastCalledWith({ scope: { schema: "public", tables }, ...rest });

    await user.click(screen.getByRole("button", { name: "Whole database" }));
    await user.click(screen.getByRole("button", { name: "SQL" }));
    expect(screen.getByRole("button", { name: "Whole schema" }).getAttribute("aria-pressed")).toBe("true");
  });

  it.each([
    ["en", "Whole database", "Whole schema"],
    ["vi", "Cả database", "Cả schema"],
  ] as const)("names what is exported, in %s", async (locale, database, schema) => {
    await changeLocale(locale);
    const { user, onEdit } = setup({ dumpNotes: () => null });
    const heading = () => screen.getByRole("heading", { level: 1 }).textContent;
    expect(heading()).toBe("Export public");
    await user.click(screen.getByRole("button", { name: "DUMP" }));
    expect(heading()).toBe("Export shop");
    await user.click(screen.getByRole("button", { name: schema }));
    expect(heading()).toBe("Export public");
    await user.click(screen.getByRole("button", { name: database }));
    expect(heading()).toBe("Export shop");
    expect(onEdit).toHaveBeenCalledTimes(3);
    await changeLocale("en");
  });

  it("needs at least one table", async () => {
    const { user } = setup({ initialTables: ["vessel"] });
    expect(screen.getByText("1 table chosen")).toBeTruthy();
    await user.click(screen.getByRole("checkbox", { name: "Structure of vessel" }));
    await user.click(screen.getByRole("checkbox", { name: "Data of vessel" }));
    expect(start().disabled).toBe(true);
    expect(screen.getByText("Choose at least one table.")).toBeTruthy();
  });

  it("changes only the tables the filter shows", async () => {
    const { user, onExport } = setup();
    await user.click(screen.getByRole("button", { name: "Chosen tables" }));
    await user.type(screen.getByRole("searchbox"), "vessel");
    await user.click(screen.getByRole("checkbox", { name: "Structure of all tables shown" }));
    await user.click(screen.getByRole("checkbox", { name: "Data of all tables shown" }));
    await user.click(start());
    expect(onExport.mock.lastCall?.[0].scope.tables.map(({ name }: ExportTable) => name)).toEqual([
      "cargo",
      "open_cargo",
    ]);
  });

  it("shows progress with Cancel, then the saved file or the reason it failed", async () => {
    const { user, onCancel } = setup({ status: { state: "running", bytes: 5 * 1024 ** 2 } });
    expect(screen.getByRole("progressbar").getAttribute("aria-valuetext")).toBe("5.0 MB so far");
    expect(screen.queryByRole("button", { name: "Export" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalledOnce();
    setup({ status: { state: "failed", message: "The connection was lost.", detail: "server closed" } });
    expect(screen.getByRole("alert").textContent).toContain("server closed");
  });
});
