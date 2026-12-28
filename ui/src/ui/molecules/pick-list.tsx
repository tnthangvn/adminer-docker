import { Check } from "lucide-react";
import { useState, type KeyboardEvent, type ReactNode } from "react";
import { Input } from "@/ui/primitives/input";

type Item = { value: string; label: ReactNode; detail?: string; text?: string; isDisabled?: boolean };
type PickListProps = {
  label: string;
  items: Item[];
  first?: ReactNode;
  selected?: string;
  noMatch: string;
  onPick: (value: string) => void;
};

function moveFocus(event: KeyboardEvent<HTMLElement>) {
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  event.preventDefault();
  const stops = [...event.currentTarget.querySelectorAll<HTMLElement>("input, button:not(:disabled)")];
  const focused = stops.findIndex((stop) => stop === document.activeElement);
  const isSearching = stops[0] instanceof HTMLInputElement && stops[0].value.trim() !== "";
  const selected = stops.findIndex((stop) => stop.matches('[aria-selected="true"]'));
  const from = focused === 0 && !isSearching && selected > 0 ? selected : focused;
  stops[from + (event.key === "ArrowDown" ? 1 : -1)]?.focus();
}

function showSelected(list: HTMLElement | null) {
  const frame = requestAnimationFrame(() => {
    const selected = list?.querySelector<HTMLElement>('[aria-selected="true"]');
    if (list && selected) list.scrollTop = selected.offsetTop - selected.offsetHeight;
  });
  return () => cancelAnimationFrame(frame);
}

export function PickList({ label, items, first, selected, noMatch, onPick }: PickListProps) {
  const [filter, setFilter] = useState("");
  const wanted = filter.trim().toLowerCase();
  const shown = items.filter(({ value, text = value }) => text.toLowerCase().includes(wanted));
  const isChoice = selected !== undefined;
  const onEnter = isChoice && !wanted ? selected : shown.find(({ isDisabled }) => !isDisabled)?.value;

  return (
    <div onKeyDown={moveFocus} className="flex min-h-0 flex-col">
      <div className="p-2">
        <Input
          type="search"
          autoFocus
          aria-label={label}
          placeholder={label}
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
          onKeyDown={(event) => {
            if (event.key !== "Enter") return;
            event.preventDefault();
            if (onEnter !== undefined) onPick(onEnter);
          }}
        />
      </div>
      <ul
        ref={showSelected}
        role={isChoice ? "listbox" : undefined}
        aria-label={isChoice ? label : undefined}
        className="relative max-h-[300px] min-h-0 overflow-auto px-1 pb-1"
      >
        {!wanted && first && <li>{first}</li>}
        {shown.map(({ value, label: content, detail, text, isDisabled }) => (
          <li key={value} role={isChoice ? "none" : undefined}>
            <PickButton
              detail={detail}
              title={text}
              disabled={isDisabled}
              isSelected={isChoice ? value === selected : undefined}
              onClick={() => onPick(value)}
            >
              {content}
            </PickButton>
          </li>
        ))}
        {shown.length === 0 && <li className="px-2.5 py-2 text-xs text-muted">{noMatch}</li>}
      </ul>
    </div>
  );
}

type PickButtonProps = {
  detail?: string;
  title?: string;
  disabled?: boolean;
  isSelected?: boolean;
  onClick: () => void;
  children: ReactNode;
};

export function PickButton({ detail, isSelected, children, ...props }: PickButtonProps) {
  return (
    <button
      type="button"
      role={isSelected === undefined ? undefined : "option"}
      aria-selected={isSelected}
      {...props}
      className="flex min-h-11 w-full items-center gap-3 rounded-[4px] px-2.5 text-left font-mono text-sm -outline-offset-2! not-disabled:hover:bg-raise disabled:opacity-60 tablet:min-h-10 tablet:text-[13px] desktop:min-h-7 desktop:text-xs"
    >
      {isSelected !== undefined && (
        <span className="flex size-3.5 shrink-0">
          {isSelected && <Check aria-hidden className="size-3.5 text-here" />}
        </span>
      )}
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {detail && <span className="max-w-[45%] truncate text-muted">{detail}</span>}
    </button>
  );
}
