import { X } from "lucide-react";
import type { ReactNode } from "react";

type ChipProps = { label: string; removeLabel: string; onPress: () => void; onRemove: () => void; children: ReactNode };

export function Chip({ label, removeLabel, onPress, onRemove, children }: ChipProps) {
  return (
    <span className="flex h-11 max-w-full shrink-0 items-center rounded-[5px] border border-edge bg-panel font-mono text-xs tablet:h-10 desktop:h-[30px]">
      <button
        type="button"
        aria-label={label}
        onClick={onPress}
        className="h-full max-w-[280px] min-w-0 truncate rounded-l-[5px] pr-1 pl-2.5 -outline-offset-2! hover:text-here"
      >
        {children}
      </button>
      <button
        type="button"
        aria-label={removeLabel}
        onClick={onRemove}
        className="flex h-full w-11 items-center justify-center rounded-r-[5px] text-muted -outline-offset-2! hover:text-fg tablet:w-9 desktop:w-7"
      >
        <X aria-hidden className="size-3.5" />
      </button>
    </span>
  );
}
