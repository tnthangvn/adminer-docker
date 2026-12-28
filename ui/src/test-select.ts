import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect } from "vitest";

export async function openList(field: HTMLElement) {
  await userEvent.click(field);
  return screen.findByRole("listbox");
}

export async function optionsOf(field: HTMLElement) {
  const list = await openList(field);
  const names = within(list)
    .getAllByRole("option")
    .map((option) => option.textContent);
  await userEvent.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
  return names;
}

export async function pickOption(field: HTMLElement, name: string) {
  const list = await openList(field);
  await userEvent.click(await within(list).findByRole("option", { name }));
}
