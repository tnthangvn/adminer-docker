import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/client/i18n";
import { addToHistory, readDraft, readHistory, writeDraft } from "@/client/sql/saved-sql";
import { SqlWorkspace, type SqlWorkspaceProps } from "@/ui/organisms/sql-editor/sql-workspace";

const SCOPE = "here/workshop";
const TABLES = [{ name: "vessel", columns: ["id", "name"] }];

beforeEach(() => {
  localStorage.clear();
  Range.prototype.getClientRects = () => [] as unknown as DOMRectList;
});

async function setup(props: Partial<SqlWorkspaceProps> = {}) {
  const handlers = { onRun: vi.fn(), onExplain: vi.fn(), onCancel: vi.fn() };
  const all: SqlWorkspaceProps = {
    scope: SCOPE,
    system: "postgresql",
    place: "public",
    tables: TABLES,
    activity: "idle",
    marks: [],
    ...handlers,
    ...props,
  };
  const { container, rerender } = render(<SqlWorkspace {...all} />);
  const editor = await screen.findByRole("textbox", { name: "SQL to run" });
  return {
    ...handlers,
    editor,
    container,
    user: userEvent.setup(),
    update: (next: Partial<SqlWorkspaceProps>) => rerender(<SqlWorkspace {...all} {...next} />),
  };
}

describe("SqlWorkspace", () => {
  it("opens the draft, runs the statement at the cursor, or everything exactly as typed", async () => {
    const draft = "  select 1;\n\nselect 2;\n";
    writeDraft(SCOPE, draft);
    const { editor, onRun } = await setup();

    fireEvent.keyDown(editor, { key: "Enter", ctrlKey: true });
    expect(onRun).toHaveBeenLastCalledWith({
      sql: "select 2;",
      from: 13,
      rowLimit: 1000,
      stopOnError: true,
      transaction: false,
    });
    fireEvent.keyDown(editor, { key: "Enter", ctrlKey: true, shiftKey: true });
    expect(onRun).toHaveBeenLastCalledWith(expect.objectContaining({ sql: draft, from: 0 }));
    expect(readHistory(SCOPE).map(({ sql }) => sql)).toEqual([draft, "select 2;"]);
  });

  it("has nothing to run while the editor is blank", async () => {
    const { editor, onRun } = await setup();
    for (const name of [/^Run/, "Explain", "Explain analyze"]) {
      expect(screen.getByRole<HTMLButtonElement>("button", { name }).disabled).toBe(true);
    }
    fireEvent.keyDown(editor, { key: "Enter", ctrlKey: true });
    expect(onRun).not.toHaveBeenCalled();
  });

  it("only accepts a row limit from 1 to 10000 and falls back to 1000", async () => {
    writeDraft(SCOPE, "select 1");
    const { user, onRun } = await setup();
    const limit = screen.getByRole<HTMLInputElement>("textbox", { name: "Row limit" });
    const run = screen.getByRole<HTMLButtonElement>("button", { name: /^Run/ });

    for (const wrong of ["0", "10001"]) {
      await user.clear(limit);
      await user.type(limit, wrong);
      expect(run.disabled).toBe(true);
      expect(screen.getByRole("alert").textContent).toBe("From 1 to 10,000 rows for each result.");
    }
    await user.clear(limit);
    await user.type(limit, "a5-0");
    await user.click(run);
    expect(onRun).toHaveBeenLastCalledWith(expect.objectContaining({ rowLimit: 50 }));
    await user.clear(limit);
    await user.tab();
    expect(limit.value).toBe("1000");
  });

  it("puts a statement from the history back and clears the history after asking", async () => {
    addToHistory(SCOPE, "select 42", 1);
    const { user, editor } = await setup();
    await user.click(screen.getByRole("button", { name: /select 42/ }));
    await waitFor(() => expect(editor.textContent).toContain("select 42"));
    expect(readDraft(SCOPE)).toBe("select 42");

    await user.click(screen.getByRole("button", { name: "Clear history" }));
    await user.click(screen.getByRole("button", { name: "Keep it" }));
    expect(readHistory(SCOPE)).toHaveLength(1);
    await user.click(screen.getByRole("button", { name: "Clear history" }));
    await user.click(screen.getByRole("button", { name: "Clear history" }));
    expect(readHistory(SCOPE)).toEqual([]);
    expect(screen.getByText("Statements you run will show up here.")).toBeTruthy();
  });

  it("underlines the word at the place of an error", async () => {
    writeDraft(SCOPE, "select 1 frm vessel");
    const { container, update } = await setup();
    update({ marks: [{ from: 9, message: "syntax error" }] });
    await waitFor(() => expect(container.querySelector(".cm-lintRange-error")?.textContent).toBe("frm"));
  });

  it("offers Cancel and starts nothing else while a statement runs", async () => {
    writeDraft(SCOPE, "select 1");
    const { user, editor, onRun, onCancel, update } = await setup({ activity: "running" });
    fireEvent.keyDown(editor, { key: "Enter", ctrlKey: true });
    expect(onRun).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalledOnce();
    update({ activity: "cancelling" });
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Cancelling…" }).disabled).toBe(true);
  });

  it("explains the statement at the cursor", async () => {
    writeDraft(SCOPE, "select 1; select 2");
    const { user, onExplain } = await setup();
    await user.click(screen.getByRole("button", { name: "Explain analyze" }));
    expect(onExplain).toHaveBeenCalledExactlyOnceWith({ sql: "select 2", from: 10, analyze: true });
  });
});
