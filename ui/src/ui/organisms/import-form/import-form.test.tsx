import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ArchiveContents, ImportNote } from "@/client/api/generated/model";
import { changeLocale } from "@/client/i18n";
import { ImportForm, type ImportFormProps } from "@/ui/organisms/import-form/import-form";

function setup(props: Partial<ImportFormProps> = {}) {
  const handlers = { onImport: vi.fn(), onCancel: vi.fn(), onChoose: vi.fn(), onEdit: vi.fn() };
  render(
    <ImportForm
      place="public"
      database="shop"
      archive={{ state: "none" }}
      tables={["vessel", "cargo"]}
      status={{ state: "idle" }}
      {...handlers}
      {...props}
    />,
  );
  return { user: userEvent.setup({ applyAccept: false }), ...handlers };
}

const contents: ArchiveContents = {
  database: "Cửa hàng",
  serverVersion: "17.2",
  created: "2026-12-28T09:05:00",
  tables: 1234,
  schemas: ["parts", "public"],
  largeObjects: true,
  complete: true,
};

const picker = () => screen.getByLabelText<HTMLInputElement>("File to import");
const start = () => screen.getByRole<HTMLButtonElement>("button", { name: "Import" });

describe("ImportForm", () => {
  it("imports an SQL file in one transaction unless told otherwise", async () => {
    const { user, onImport, onChoose } = setup();
    expect(start().disabled).toBe(true);
    expect(screen.getByText("Choose a file first.")).toBeTruthy();
    const file = new File(["select 1"], "Backup.SQL.gz");
    await user.upload(picker(), file);
    expect(onChoose).toHaveBeenLastCalledWith(file);
    await user.click(start());
    expect(onImport).toHaveBeenLastCalledWith({
      kind: "sql",
      file,
      stopOnError: true,
      transaction: true,
      replace: false,
    });

    await user.click(screen.getByRole("checkbox", { name: /In one transaction/ }));
    await user.click(screen.getByRole("checkbox", { name: "Stop on error" }));
    await user.click(start());
    expect(onImport).toHaveBeenLastCalledWith(expect.objectContaining({ stopOnError: false, transaction: false }));
  });

  it.each([
    ["en", "Import into", "Goes into the database shop"],
    ["vi", "Import vào", "File được đưa vào database shop"],
  ] as const)("names the database once a dump is chosen, in %s", async (locale, title, target) => {
    await changeLocale(locale);
    const heading = () => screen.getByRole("heading", { level: 1 }).textContent;
    const input = () => document.querySelector<HTMLInputElement>('input[type="file"]')!;
    const { user } = setup({ archive: { state: "reading" } });
    expect(heading()).toBe(`${title} public`);
    await user.upload(input(), new File(["PGDMP"], "Yard.dump.gz"));
    expect(heading()).toBe(`${title} shop`);
    await user.upload(input(), new File(["select 1"], "yard.sql"));
    expect(heading()).toBe(`${title} public`);
    cleanup();

    const read = setup({ archive: { state: "read", contents } });
    await read.user.upload(input(), new File(["PGDMP"], "yard.sql"));
    expect(heading()).toBe(`${title} shop`);
    expect(screen.getByText(new RegExp(target))).toBeTruthy();
    cleanup();

    const text = setup({ archive: { state: "none" } });
    await text.user.upload(input(), new File(["select 1"], "yard.dump"));
    expect(heading()).toBe(`${title} public`);
    expect(screen.queryByText(new RegExp(target))).toBeNull();
    await changeLocale("en");
  });

  it("tells when a choice changes", async () => {
    const { user, onEdit } = setup({ archive: { state: "read", contents } });
    await user.upload(picker(), new File(["PGDMP"], "yard.dump"));
    expect(onEdit).not.toHaveBeenCalled();
    await user.click(screen.getByRole("checkbox", { name: /In one transaction/ }));
    await user.click(screen.getByRole("checkbox", { name: "Stop on error" }));
    await user.click(screen.getByRole("checkbox", { name: /Replace objects/ }));
    expect(onEdit).toHaveBeenCalledTimes(3);
    await user.upload(picker(), new File(["a"], "cargo.csv"));
    await user.click(screen.getByRole("checkbox", { name: /first line/ }));
    await user.click(screen.getByRole("button", { name: "Update them" }));
    expect(onEdit).toHaveBeenCalledTimes(5);
  });

  it("needs a table for a CSV file and suggests the one with the same name", async () => {
    const { user, onImport } = setup();
    await user.upload(picker(), new File(["a"], "rows.csv"));
    expect(start().disabled).toBe(true);
    expect(screen.getByText("Choose the table that gets the rows.")).toBeTruthy();

    const file = new File(["a"], "cargo.tsv");
    await user.upload(picker(), file);
    expect(screen.getByRole("combobox", { name: "Table" }).textContent).toBe("cargo");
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

  it.each(["shop.dump", "shop.BACKUP", "shop.pgdump", "shop.dump.gz"])("takes the dump %s", async (name) => {
    const { user, onImport } = setup();
    const file = new File(["PGDMP"], name);
    await user.upload(picker(), file);
    await user.click(start());
    expect(onImport).toHaveBeenCalledWith(expect.objectContaining({ kind: "sql", file }));
  });

  it("shows what is in a dump and where it goes before it starts", async () => {
    const { user } = setup({ archive: { state: "read", contents } });
    await user.upload(picker(), new File(["PGDMP"], "a.dump"));
    const facts = within(screen.getByRole("region", { name: "In this file" }))
      .getAllByRole("definition")
      .map(({ textContent }) => textContent);
    expect(facts).toEqual(["Cửa hàng", "17.2", "Dec 28, 2026, 9:05 AM", "1,234", "parts, public", "Included"]);
    expect(screen.getByText(/Goes into the database shop, into the schemas in the file/)).toBeTruthy();
    expect(screen.getByText(/Owners, privileges and tablespaces .* are not restored/)).toBeTruthy();
    expect(screen.queryByText(/Only the start/)).toBeNull();
  });

  it("replaces objects only when told to, and says what is lost", async () => {
    const { user, onImport } = setup({ archive: { state: "read", contents: { ...contents, complete: false } } });
    await user.upload(picker(), new File(["PGDMP"], "a.dump"));
    expect(screen.getByText(/Only the start of this file was read/)).toBeTruthy();
    const replace = () => screen.getByRole<HTMLInputElement>("checkbox", { name: /Replace objects/ });
    expect(replace().checked).toBe(false);
    expect(screen.queryByRole("alert")).toBeNull();
    await user.click(replace());
    expect(screen.getByRole("alert").textContent).toMatch(/in shop .* deleted with all its rows/);
    expect(screen.getByRole("alert").textContent).not.toContain("cannot be undone");
    await user.click(screen.getByRole("checkbox", { name: /In one transaction/ }));
    expect(screen.getByRole("alert").textContent).toContain("cannot be undone");
    await user.click(start());
    expect(onImport).toHaveBeenLastCalledWith(expect.objectContaining({ replace: true, transaction: false }));

    await user.upload(picker(), new File(["PGDMP"], "other.dump"));
    expect(replace().checked).toBe(false);
  });

  it("does not start with a file that cannot be restored or is still being read", async () => {
    const file = new File(["PGDMP"], "a.dump");
    const { user } = setup({ archive: { state: "refused", message: "This is a .tar file.", detail: "tar" } });
    await user.upload(picker(), file);
    expect(screen.getByRole("alert").textContent).toContain("This is a .tar file.");
    expect(start().disabled).toBe(true);
    cleanup();
    setup({ archive: { state: "reading" } });
    await user.upload(picker(), file);
    expect(screen.getByText("Reading what is in this file…")).toBeTruthy();
    expect(start().disabled).toBe(true);
  });

  it("names the objects that failed and what was left out", () => {
    const notes: ImportNote[] = [
      { kind: "privileges", count: 3 },
      { kind: "extensionKept", count: 1, object: "citext" },
      { kind: "notRestored", count: 1, object: "EXTENSION postgis", message: "not available" },
    ];
    const errors = [{ statement: 9, line: 0, object: "TABLE parts.item", message: "already exists" }];
    const result = { statements: 9, failed: 1, elapsedMs: 5, errors, archive: { contents, notes, committed: false } };
    setup({ status: { state: "done", isUndone: true, result } });
    const row = within(screen.getByRole("table", { name: "Statements that failed" })).getAllByRole("row")[1]!;
    expect(row.textContent).toBe("TABLE parts.item9already exists");
    const items = within(screen.getByRole("region", { name: "Good to know" })).getAllByRole("listitem");
    expect(items.map(({ textContent }) => textContent)).toEqual([
      "3 sets of privileges were not restored.",
      "The extension citext was already there and was kept as it is.",
      expect.stringMatching(/^EXTENSION postgis could not be restored.*not available$/),
    ]);
    expect(screen.getByRole("region", { name: "In this file" })).toBeTruthy();
  });
});
