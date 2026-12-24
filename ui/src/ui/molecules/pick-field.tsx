import { ChevronDown } from "lucide-react";
import { useState, type ComponentProps } from "react";
import { PickButton, PickList } from "@/ui/molecules/pick-list";
import { Button } from "@/ui/primitives/button";
import { Popover } from "@/ui/primitives/popover";
import { cn } from "@/ui/utils";

type PickFieldProps = Omit<ComponentProps<typeof Button>, "value" | "onClick"> & {
  label: string;
  value: string;
  placeholder: string;
  items: ComponentProps<typeof PickList>["items"];
  first?: { label: string; onPick: () => void };
  findLabel: string;
  noMatch: string;
  onPick: (value: string) => void;
};

export function PickField(props: PickFieldProps) {
  const { label, value, placeholder, items, first, findLabel, noMatch, onPick, ...buttonProps } = props;
  const [isOpen, setIsOpen] = useState(false);
  const closeAfter = (pick: () => void) => {
    setIsOpen(false);
    pick();
  };

  return (
    <Popover
      label={placeholder}
      open={isOpen}
      onOpenChange={setIsOpen}
      trigger={
        <Button
          aria-label={`${label}: ${value || placeholder}`}
          {...buttonProps}
          className={cn(
            "w-full min-w-0 justify-between bg-ink px-2.5 font-mono aria-invalid:border-bin desktop:h-[34px]",
            buttonProps.className,
          )}
        >
          <span className={cn("truncate", !value && "font-sans text-muted")}>{value || placeholder}</span>
          <ChevronDown aria-hidden className="size-4 shrink-0 text-muted desktop:size-3.5" />
        </Button>
      }
    >
      <PickList
        label={findLabel}
        noMatch={noMatch}
        items={items}
        first={first && <PickButton onClick={() => closeAfter(first.onPick)}>{first.label}</PickButton>}
        onPick={(picked) => closeAfter(() => onPick(picked))}
      />
    </Popover>
  );
}
