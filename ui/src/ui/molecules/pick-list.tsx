import { Check } from "lucide-react";
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Input } from "@/ui/primitives/input";
import { cn } from "@/ui/utils";

const CURRENT = '[aria-selected="true"]';

type Item = { value: string; label: ReactNode; detail?: string; text?: string; isDisabled?: boolean };
type PickListProps = {
  label: string;
  items: Item[];
  first?: ReactNode;
  pinned?: ReactNode;
  current?: string;
  isTall?: boolean;
  noMatch: string;
  onPick: (value: string) => void;
};

function moveFocus(event: KeyboardEvent<HTMLElement>) {
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  event.preventDefault();
  const list = event.currentTarget;
  const active = document.activeElement;
  if (event.key === "ArrowDown" && active instanceof HTMLInputElement && !active.value.trim()) {
    const current = list.querySelector<HTMLElement>(`${CURRENT}:not(:disabled)`);
    if (current) return current.focus();
  }
  const stops = [...list.querySelectorAll<HTMLElement>("input, button:not(:disabled)")];
  const next = stops.findIndex((stop) => stop === active) + (event.key === "ArrowDown" ? 1 : -1);
  stops[next]?.focus();
}

export function PickList({ label, items, first, pinned, current, isTall, noMatch, onPick }: PickListProps) {
  const [filter, setFilter] = useState("");
  const listRef = useRef<HTMLUListElement>(null);
  const wanted = filter.trim().toLowerCase();
  const shown = items.filter(({ value, text = value }) => text.toLowerCase().includes(wanted));
  const hasCurrent = current !== undefined;
  const onEnter = hasCurrent && !wanted ? current : shown.find(({ isDisabled }) => !isDisabled)?.value;

  useEffect(() => {
    const frame = requestAnimationFrame(() => {
      const list = listRef.current;
      const marked = list?.querySelector<HTMLElement>(CURRENT);
      if (list && marked) list.scrollTop = marked.offsetTop - (list.clientHeight - marked.offsetHeight) / 2;
    });
    return () => cancelAnimationFrame(frame);
  }, []);

  return (
    <div onKeyDown={moveFocus} className="flex min-h-0 flex-col">
      {pinned}
      <div className="p-2">
        <Input
          type="search"
          autoFocus
          aria-label={label}
          placeholder={label}
          value={filter}
          onChange={(event) => {
            setFilter(event.target.value);
            if (listRef.current) listRef.current.scrollTop = 0;
          }}
          onKeyDown={(event) => {
            if (event.key !== "Enter") return;
            event.preventDefault();
            if (onEnter !== undefined) onPick(onEnter);
          }}
        />
      </div>
      <ul
        ref={listRef}
        role={hasCurrent ? "listbox" : undefined}
        aria-label={hasCurrent ? label : undefined}
        className={cn("relative min-h-0 overflow-auto px-1 pb-1", !isTall && "max-h-[300px]")}
      >
        {!wanted && first && <li>{first}</li>}
        {shown.map(({ value, label: content, detail, text, isDisabled }) => (
          <li key={value} role={hasCurrent ? "none" : undefined}>
            <PickButton
              detail={detail}
              title={text}
              disabled={isDisabled}
              isCurrent={hasCurrent ? value === current : undefined}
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
  isCurrent?: boolean;
  onClick: () => void;
  children: ReactNode;
};

export function PickButton({ detail, isCurrent, children, ...props }: PickButtonProps) {
  return (
    <button
      type="button"
      role={isCurrent === undefined ? undefined : "option"}
      aria-selected={isCurrent}
      {...props}
      className="flex min-h-11 w-full items-center gap-3 rounded-[4px] px-2.5 text-left font-mono text-sm -outline-offset-2! not-disabled:hover:bg-raise disabled:opacity-60 tablet:min-h-10 tablet:text-[13px] desktop:min-h-7 desktop:text-xs"
    >
      {isCurrent !== undefined && (
        <span className="-mr-1 flex size-3.5 shrink-0">
          {isCurrent && <Check aria-hidden className="size-3.5 text-here" />}
        </span>
      )}
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {detail && <span className="max-w-[45%] truncate text-muted">{detail}</span>}
    </button>
  );
}
