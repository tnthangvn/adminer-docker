import type { ComponentProps } from "react";
import { Input } from "@/ui/primitives/input";

type DecimalInputProps = Omit<ComponentProps<typeof Input>, "type" | "inputMode" | "value" | "onChange"> & {
  value: string;
  onValueChange: (value: string) => void;
};

export function DecimalInput({ onValueChange, ...props }: DecimalInputProps) {
  return (
    <Input
      type="text"
      inputMode="decimal"
      onChange={(event) => {
        const next = event.target.value.trim();
        if (/^[-+.\de]*$/i.test(next)) onValueChange(next);
      }}
      {...props}
    />
  );
}
