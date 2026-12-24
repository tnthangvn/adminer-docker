import { ArrowDown, ArrowUp } from "lucide-react";
import { HeaderCell } from "@/ui/primitives/table";
import { cn } from "@/ui/utils";

type SortHeaderProps = {
  label: string;
  direction?: "ascending" | "descending";
  alignEnd?: boolean;
  className?: string;
  onSort: () => void;
};

export function SortHeader({ label, direction, alignEnd, className, onSort }: SortHeaderProps) {
  const Arrow = direction === "ascending" ? ArrowUp : ArrowDown;

  return (
    <HeaderCell aria-sort={direction ?? "none"} className={cn("px-0", className)}>
      <button
        type="button"
        onClick={onSort}
        className={cn(
          "flex h-full w-full items-center gap-1 px-3 -outline-offset-2! hover:text-fg",
          alignEnd && "justify-end",
          direction && "text-fg",
        )}
      >
        {label}
        {direction && <Arrow aria-hidden className="size-3.5 shrink-0" />}
      </button>
    </HeaderCell>
  );
}
