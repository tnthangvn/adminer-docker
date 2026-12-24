import type { ComponentProps } from "react";
import { cn } from "@/ui/utils";

export function Input({ className, ...props }: ComponentProps<"input">) {
  return (
    <input
      autoComplete="off"
      autoCapitalize="none"
      autoCorrect="off"
      spellCheck={false}
      className={cn(
        "h-11 w-full min-w-0 rounded-[5px] border border-edge bg-ink px-2.5 font-mono text-base text-fg placeholder:text-muted aria-invalid:border-bin tablet:h-10 tablet:text-sm desktop:h-[34px] desktop:text-xs",
        className,
      )}
      {...props}
    />
  );
}
