import type { ComponentProps } from "react";
import { cn } from "@/ui/utils";

export function Button({ className, type = "button", ...props }: ComponentProps<"button">) {
  return (
    <button
      type={type}
      className={cn(
        "inline-flex h-11 items-center justify-center rounded-[5px] border border-edge bg-raise px-3.5 text-sm text-fg not-disabled:hover:border-wire disabled:opacity-60 motion-safe:transition-colors tablet:h-10 tablet:text-[13px] desktop:h-[30px] desktop:px-3 desktop:text-xs",
        className,
      )}
      {...props}
    />
  );
}
