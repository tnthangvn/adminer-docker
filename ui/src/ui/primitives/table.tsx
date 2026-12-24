import type { ComponentProps } from "react";
import { cn } from "@/ui/utils";

const CELL = "h-8 border-b border-rule px-3 text-left font-normal whitespace-nowrap tablet:max-desktop:h-11";

export function Table({ className, ...props }: ComponentProps<"table">) {
  return <table className={cn("w-full table-fixed border-separate border-spacing-0 text-xs", className)} {...props} />;
}

export function HeaderCell({ className, ...props }: ComponentProps<"th">) {
  return (
    <th
      scope="col"
      className={cn(CELL, "sticky top-0 z-1 h-[34px] border-edge bg-panel text-muted", className)}
      {...props}
    />
  );
}

export function RowHeaderCell({ className, ...props }: ComponentProps<"th">) {
  return <th scope="row" className={cn(CELL, "font-mono group-hover:bg-raise", className)} {...props} />;
}

export function Cell({ className, ...props }: ComponentProps<"td">) {
  return <td className={cn(CELL, "font-mono group-hover:bg-raise", className)} {...props} />;
}
