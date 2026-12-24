import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import "@/client/i18n";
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
  render(
    <ExportForm
      schema="public"
      place="public"
      hasSchemas
      tables={TABLES}
      status={{ state: "idle" }}
      onExport={onExport}
      onCancel={onCancel}
      {...props}
    />,
  );
  return { user: userEvent.setup(), onExport, onCancel };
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
