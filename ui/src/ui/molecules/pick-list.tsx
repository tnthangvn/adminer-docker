import { useState, type KeyboardEvent, type ReactNode } from "react";
import { Input } from "@/ui/primitives/input";

type Item = { value: string; label: ReactNode; detail?: string };
type PickListProps = {
  label: string;
  items: Item[];
  first?: ReactNode;
  noMatch: string;
  onPick: (value: string) => void;
};

function moveFocus(event: KeyboardEvent<HTMLElement>) {
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  event.preventDefault();
  const stops = [...event.currentTarget.querySelectorAll<HTMLElement>("input, button")];
  const next = stops.findIndex((stop) => stop === document.activeElement) + (event.key === "ArrowDown" ? 1 : -1);
  stops[next]?.focus();
}

export function PickList({ label, items, first, noMatch, onPick }: PickListProps) {
  const [filter, setFilter] = useState("");
  const wanted = filter.trim().toLowerCase();
  const shown = items.filter(({ value }) => value.toLowerCase().includes(wanted));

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
            if (shown[0]) onPick(shown[0].value);
          }}
        />
      </div>
      <ul className="max-h-[300px] min-h-0 overflow-auto px-1 pb-1">
        {!wanted && first && <li>{first}</li>}
        {shown.map(({ value, label: text, detail }) => (
          <li key={value}>
            <PickButton detail={detail} onClick={() => onPick(value)}>
              {text}
            </PickButton>
          </li>
        ))}
        {shown.length === 0 && <li className="px-2.5 py-2 text-xs text-muted">{noMatch}</li>}
      </ul>
    </div>
  );
}

type PickButtonProps = { detail?: string; onClick: () => void; children: ReactNode };

export function PickButton({ detail, onClick, children }: PickButtonProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex h-11 w-full items-center gap-3 rounded-[4px] px-2.5 text-left font-mono text-sm -outline-offset-2! hover:bg-raise tablet:h-10 tablet:text-[13px] desktop:h-7 desktop:text-xs"
    >
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {detail && <span className="max-w-[45%] truncate text-muted">{detail}</span>}
    </button>
  );
}
