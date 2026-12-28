import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState, type ComponentProps } from "react";
import { beforeEach, expect, test, vi } from "vitest";
import { changeLocale } from "@/client/i18n";
import { Field } from "@/ui/molecules/field";
import { SearchSelect } from "@/ui/molecules/search-select";
import { AlertDialog } from "@/ui/primitives/alert-dialog";
import { Popover } from "@/ui/primitives/popover";

const RULES = [
  { value: "", label: "Choose a rule" },
  { value: "no", label: "NO ACTION" },
  { value: "cascade", label: "CASCADE" },
  { value: "null", label: "SET NULL" },
  { value: "default", label: "SET DEFAULT", isDisabled: true },
  { value: "vi", label: "Tiếng Việt", lang: "vi" },
];

type RuleProps = Partial<ComponentProps<typeof SearchSelect<string>>> & { initial?: string; onPick?: () => void };

function Rule({ initial = "cascade", onPick, ...props }: RuleProps) {
  const [value, setValue] = useState(initial);
  return (
    <Field label="Rule">
      {(control) => (
        <SearchSelect
          {...control}
          value={value}
          options={RULES}
          onChange={(next) => {
            setValue(next);
            onPick?.();
          }}
          {...props}
        />
      )}
    </Field>
  );
}

const user = userEvent.setup();
const trigger = () => screen.getByRole("combobox", { name: "Rule" });
const search = () => screen.getByRole("searchbox", { name: "Find in the list" });
const labels = () => screen.queryAllByRole("option").map((option) => option.textContent);
const closed = () => waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());

beforeEach(() => changeLocale("en"));

test("opens with the search box focused and the current value marked", async () => {
  render(<Rule />);
  expect(trigger().textContent).toBe("CASCADE");
  expect(trigger().getAttribute("aria-expanded")).toBe("false");
  await user.click(trigger());
  expect(trigger().getAttribute("aria-expanded")).toBe("true");
  expect(document.activeElement).toBe(search());
  expect(labels()).toEqual(RULES.map(({ label }) => label));
  expect(screen.getByRole("option", { selected: true }).textContent).toBe("CASCADE");
});

test("finds by the text on screen whatever the case, and says when nothing matches", async () => {
  render(<Rule />);
  await user.click(trigger());
  await user.type(search(), "set n");
  expect(labels()).toEqual(["SET NULL"]);
  await user.clear(search());
  await user.type(search(), "TIẾNG");
  expect(labels()).toEqual(["Tiếng Việt"]);
  await user.clear(search());
  await user.type(search(), "zzz");
  expect(labels()).toEqual([]);
  expect(screen.getByText("No choice matches")).toBeTruthy();
  await user.keyboard("{Enter}");
  expect(trigger().textContent).toBe("CASCADE");
});

test("a click chooses, closes the list and returns to the field", async () => {
  render(<Rule />);
  await user.click(trigger());
  await user.click(screen.getByRole("option", { name: "SET NULL" }));
  await closed();
  expect(trigger().textContent).toBe("SET NULL");
  await waitFor(() => expect(document.activeElement).toBe(trigger()));
});

test("a second click on the field closes the list", async () => {
  render(<Rule />);
  await user.click(trigger());
  expect(document.getElementById(trigger().getAttribute("aria-controls")!)?.contains(search())).toBe(true);
  await user.click(trigger());
  await closed();
  expect(trigger().getAttribute("aria-expanded")).toBe("false");
});

test("an empty choice can be chosen again", async () => {
  render(<Rule />);
  await user.click(trigger());
  await user.click(screen.getByRole("option", { name: "Choose a rule" }));
  expect(trigger().textContent).toBe("Choose a rule");
});

test("Enter takes the first match that can be chosen", async () => {
  const submitted = vi.fn((event: { preventDefault: () => void }) => event.preventDefault());
  render(
    <form onSubmit={submitted}>
      <Rule />
    </form>,
  );
  await user.click(trigger());
  await user.type(search(), "set{Enter}");
  expect(trigger().textContent).toBe("SET NULL");
  await user.click(trigger());
  await user.type(search(), "set def{Enter}");
  expect(trigger().textContent).toBe("SET NULL");
  expect(submitted).not.toHaveBeenCalled();
});

test("choosing the current value again is not a change", async () => {
  const onPick = vi.fn();
  render(<Rule onPick={onPick} />);
  await user.click(trigger());
  await user.keyboard("{Enter}");
  await closed();
  await user.click(trigger());
  await user.click(screen.getByRole("option", { name: "CASCADE" }));
  await closed();
  expect(onPick).not.toHaveBeenCalled();
});

test("arrows open the list, walk from the current value and skip what cannot be chosen", async () => {
  render(<Rule />);
  await user.tab();
  expect(document.activeElement).toBe(trigger());
  await user.keyboard("{ArrowDown}");
  expect(document.activeElement).toBe(search());
  await user.keyboard("{ArrowDown}");
  expect(document.activeElement).toBe(screen.getByRole("option", { name: "CASCADE" }));
  await user.keyboard("{ArrowDown}");
  expect(document.activeElement).toBe(screen.getByRole("option", { name: "SET NULL" }));
  await user.keyboard("{ArrowDown}{Enter}");
  expect(trigger().textContent).toBe("Tiếng Việt");
  await waitFor(() => expect(document.activeElement).toBe(trigger()));
  await user.keyboard("{ArrowUp}{ArrowDown}{ArrowUp}{Enter}");
  expect(trigger().textContent).toBe("SET NULL");
});

test("arrows start at the first match after a search, and typing goes on in the search box", async () => {
  render(<Rule />);
  await user.click(trigger());
  await user.keyboard("n{ArrowDown}");
  expect(document.activeElement).toBe(screen.getByRole("option", { name: "NO ACTION" }));
  await user.keyboard("u");
  expect(document.activeElement).toBe(search());
  expect(labels()).toEqual(["SET NULL"]);
});

test("typing on the closed field starts a search", async () => {
  render(<Rule />);
  await user.tab();
  await user.keyboard("null{Enter}");
  expect(trigger().textContent).toBe("SET NULL");
});

test("Tab goes on to the next field, with the option the person walked to", async () => {
  render(
    <>
      <Rule />
      <input aria-label="Next" />
    </>,
  );
  await user.click(trigger());
  await user.tab();
  await closed();
  const next = screen.getByRole("textbox", { name: "Next" });
  expect(document.activeElement).toBe(next);
  expect(trigger().textContent).toBe("CASCADE");
  await user.click(trigger());
  await user.keyboard("{ArrowDown}{ArrowDown}");
  await user.tab();
  await closed();
  expect(trigger().textContent).toBe("SET NULL");
  expect(document.activeElement).toBe(next);
  await new Promise((resolve) => setTimeout(resolve, 5));
  expect(document.activeElement).toBe(next);
});

test("Escape and a paste stay in the list, not in the editor around it", async () => {
  const onOpenChange = vi.fn();
  const onKeyDown = vi.fn();
  const onPaste = vi.fn();
  render(
    <Popover label="Editor" open onOpenChange={onOpenChange} trigger={<button type="button">Edit</button>}>
      <div onKeyDown={onKeyDown} onPaste={onPaste}>
        <Rule />
      </div>
    </Popover>,
  );
  await user.click(trigger());
  onKeyDown.mockClear();
  await user.paste("a\nb");
  await user.keyboard("{Escape}");
  await closed();
  expect(trigger().textContent).toBe("CASCADE");
  await waitFor(() => expect(document.activeElement).toBe(trigger()));
  expect([onOpenChange, onKeyDown, onPaste].map((spy) => spy.mock.calls.length)).toEqual([0, 0, 0]);
  await user.keyboard("{Escape}");
  expect(onOpenChange).toHaveBeenCalledWith(false);
});

test("works inside a dialog, and Escape leaves the dialog open", async () => {
  const onCancel = vi.fn();
  render(
    <AlertDialog title="Move" description="Where to" onCancel={onCancel}>
      <Rule />
    </AlertDialog>,
  );
  await user.click(trigger());
  expect(document.activeElement).toBe(search());
  await user.keyboard("{Escape}");
  await closed();
  expect(onCancel).not.toHaveBeenCalled();
  await user.click(trigger());
  await user.click(screen.getByRole("option", { name: "NO ACTION" }));
  expect(trigger().textContent).toBe("NO ACTION");
});

test("a required field without a value stops the submit, says so and takes the focus", async () => {
  const onSubmit = vi.fn((event: { preventDefault: () => void }) => event.preventDefault());
  render(
    <form onSubmit={onSubmit}>
      <Rule initial="" required />
      <button>Go</button>
    </form>,
  );
  expect(trigger().getAttribute("aria-required")).toBe("true");
  await user.click(screen.getByRole("button", { name: "Go" }));
  expect(onSubmit).not.toHaveBeenCalled();
  const problem = screen.getByRole("alert");
  expect(problem.textContent).toBe("Choose a value.");
  expect(trigger().getAttribute("aria-invalid")).toBe("true");
  expect(trigger().getAttribute("aria-describedby")).toBe(problem.id);
  expect(document.activeElement).toBe(trigger());
  await user.keyboard("casc{Enter}");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(trigger().getAttribute("aria-invalid")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Go" }));
  expect(onSubmit).toHaveBeenCalledOnce();
});

test("a disabled field does not open", async () => {
  render(
    <fieldset disabled>
      <Rule />
    </fieldset>,
  );
  await user.click(trigger());
  expect(screen.queryByRole("listbox")).toBeNull();
});

test("keeps the error of the field, the language of a choice and the full text of a long one", async () => {
  render(
    <Field label="Rule" error="Not allowed">
      {(control) => <SearchSelect {...control} value="vi" options={RULES} onChange={() => {}} />}
    </Field>,
  );
  expect(trigger().getAttribute("aria-invalid")).toBe("true");
  expect(document.getElementById(trigger().getAttribute("aria-describedby")!)?.textContent).toBe("Not allowed");
  expect(within(trigger()).getByText("Tiếng Việt").lang).toBe("vi");
  await user.click(trigger());
  const option = screen.getByRole("option", { name: "Tiếng Việt" });
  expect(within(option).getByText("Tiếng Việt").lang).toBe("vi");
  expect(option.title).toBe("Tiếng Việt");
});
