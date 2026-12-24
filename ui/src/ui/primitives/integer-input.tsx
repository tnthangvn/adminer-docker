import type { ComponentProps } from "react";
import { Input } from "@/ui/primitives/input";

type IntegerInputProps = Omit<ComponentProps<typeof Input>, "type" | "inputMode" | "value" | "onChange"> & {
  value: string;
  onValueChange: (value: string) => void;
};

export function IntegerInput({ onValueChange, ...props }: IntegerInputProps) {
  return (
    <Input
      type="text"
      inputMode="numeric"
      onChange={(event) => onValueChange(event.target.value.replace(/\D/g, ""))}
      {...props}
    />
  );
}
