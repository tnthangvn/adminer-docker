import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import "@/client/i18n";
import { ImportForm, type ImportFormProps } from "@/ui/organisms/import-form/import-form";

function setup(props: Partial<ImportFormProps> = {}) {
  const handlers = { onImport: vi.fn(), onCancel: vi.fn(), onReset: vi.fn() };
  render(
    <ImportForm place="public" tables={["vessel", "cargo"]} status={{ state: "idle" }} {...handlers} {...props} />,
  );
  return { user: userEvent.setup({ applyAccept: false }), ...handlers };
}

const picker = () => screen.getByLabelText<HTMLInputElement>("File to import");
const start = () => screen.getByRole<HTMLButtonElement>("button", { name: "Import" });

describe("ImportForm", () => {
  it("imports an SQL file in one transaction unless told otherwise", async () => {
    const { user, onImport, onReset } = setup();
    expect(start().disabled).toBe(true);
    expect(screen.getByText("Choose a file first.")).toBeTruthy();
    const file = new File(["select 1"], "Backup.SQL.gz");
    await user.upload(picker(), file);
    expect(onReset).toHaveBeenCalled();
    await user.click(start());
    expect(onImport).toHaveBeenLastCalledWith({ kind: "sql", file, stopOnError: true, transaction: true });

    await user.click(screen.getByRole("checkbox", { name: /In one transaction/ }));
    await user.click(screen.getByRole("checkbox", { name: "Stop on error" }));
    await user.click(start());
    expect(onImport).toHaveBeenLastCalledWith({ kind: "sql", file, stopOnError: false, transaction: false });
  });

  it("needs a table for a CSV file and suggests the one with the same name", async () => {
    const { user, onImport } = setup();
    await user.upload(picker(), new File(["a"], "rows.csv"));
    expect(start().disabled).toBe(true);
    expect(screen.getByText("Choose the table that gets the rows.")).toBeTruthy();

    const file = new File(["a"], "cargo.tsv");
    await user.upload(picker(), file);
    expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "Table" }).value).toBe("cargo");
    await user.click(screen.getByRole("button", { name: "Update them" }));
    await user.click(start());
    expect(onImport).toHaveBeenLastCalledWith({
      kind: "rows",
      file,
      table: "cargo",
      format: "tsv",
      header: true,
      mode: "upsert",
    });
  });

  it("takes a dropped file and turns down several or unknown ones", () => {
    setup();
    const zone = picker().closest("label")!;
    const drop = (...names: string[]) =>
      fireEvent.drop(zone, { dataTransfer: { files: names.map((name) => new File(["a"], name)) } });
    drop("a.sql", "b.sql");
    expect(screen.getByRole("alert").textContent).toBe("Choose one file at a time.");
    drop("photo.gz");
    expect(screen.getByRole("alert").textContent).toContain("photo.gz cannot be imported");
    expect(start().disabled).toBe(true);
    drop("a.sql");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(start().disabled).toBe(false);
  });

  it("lists the statements that failed by line", () => {
    setup({
      status: {
        state: "done",
        isUndone: true,
        result: {
          statements: 1200,
          failed: 101,
          elapsedMs: 2340,
          errors: [{ statement: 7, line: 31, message: 'relation "box" does not exist' }],
        },
      },
    });
    expect(screen.getByRole("status").textContent).toBe(
      "Ran 1,200 statements in 2.3 s.101 statements failed. Showing the first 1.Nothing was changed, because the import ran in one transaction.",
    );
    const row = within(screen.getByRole("table", { name: "Statements that failed" })).getAllByRole("row")[1]!;
    expect(row.textContent).toBe('317relation "box" does not exist');
  });

  it.each([
    ["Vessel.csv.gz", "csv"],
    ["cargo.TSV.GZ", "tsv"],
  ])("takes the packed file %s", async (name, format) => {
    const { user, onImport } = setup();
    await user.upload(picker(), new File(["a"], name));
    await user.click(start());
    const table = name.split(".")[0]!.toLowerCase();
    expect(onImport).toHaveBeenCalledWith(expect.objectContaining({ kind: "rows", table, format }));
  });

  it("does not promise to undo everything where the database commits by itself", async () => {
    const report = { statements: 2, failed: 1, elapsedMs: 5, errors: [{ statement: 2, line: 1, message: "no" }] };
    setup({ commitsItself: true, status: { state: "done", result: report, isUndone: true } });
    expect(screen.getByText(/MySQL keeps some changes/)).toBeTruthy();
    expect(screen.queryByText(/Nothing was changed/)).toBeNull();
  });
});
