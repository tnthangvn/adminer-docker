import type { ComponentProps } from "react";
import { cn } from "@/ui/utils";

export function Textarea({ className, value, ...props }: ComponentProps<"textarea">) {
  return (
    <textarea
      rows={1}
      autoComplete="off"
      autoCapitalize="none"
      autoCorrect="off"
      spellCheck={false}
      className={cn(
        "field-sizing-content max-h-[40vh] min-h-11 w-full min-w-0 resize-y rounded-[5px] border border-edge bg-ink px-2.5 py-2.5 font-mono text-base text-fg placeholder:text-muted aria-invalid:border-bin tablet:min-h-10 tablet:py-2 tablet:text-sm desktop:min-h-[34px] desktop:text-xs",
        className,
      )}
      value={typeof value === "string" ? value.replace(/\r\n?/g, "\n") : value}
      {...props}
    />
  );
}
