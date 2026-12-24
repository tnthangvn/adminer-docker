import type { ComponentProps, Ref } from "react";
import { cn } from "@/ui/utils";

type CheckboxProps = Omit<ComponentProps<"input">, "type"> & { isMixed?: boolean };

export function Checkbox({ isMixed = false, className, ...props }: CheckboxProps) {
  const setMixed: Ref<HTMLInputElement> = (input) => {
    if (input) input.indeterminate = isMixed;
  };
  return (
    <input
      ref={setMixed}
      type="checkbox"
      className={cn("block size-5 shrink-0 cursor-pointer accent-amber desktop:size-3.5", className)}
      {...props}
    />
  );
}
