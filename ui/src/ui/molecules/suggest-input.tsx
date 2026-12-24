import { ChevronDown } from "lucide-react";
import { useState, type ComponentProps } from "react";
import { PickList } from "@/ui/molecules/pick-list";
import { Input } from "@/ui/primitives/input";
import { Popover } from "@/ui/primitives/popover";

type SuggestInputProps = Omit<ComponentProps<typeof Input>, "value" | "onChange" | "list"> & {
  value: string;
  onValueChange: (value: string) => void;
  items: ComponentProps<typeof PickList>["items"];
  openLabel: string;
  findLabel: string;
  noMatch: string;
};

export function SuggestInput(props: SuggestInputProps) {
  const { value, onValueChange, items, openLabel, findLabel, noMatch, ...inputProps } = props;
  const [isOpen, setIsOpen] = useState(false);

  return (
    <span className="relative block">
      <Input
        value={value}
        onChange={(event) => onValueChange(event.target.value)}
        {...inputProps}
        className="pr-11 desktop:pr-8"
      />
      <Popover
        label={openLabel}
        align="end"
        open={isOpen}
        onOpenChange={setIsOpen}
        trigger={
          <button
            type="button"
            aria-label={openLabel}
            disabled={inputProps.disabled}
            className="absolute inset-y-px right-px flex w-10 items-center justify-center rounded-[5px] text-muted hover:text-fg desktop:w-7"
          >
            <ChevronDown aria-hidden className="size-4 desktop:size-3.5" />
          </button>
        }
      >
        <PickList
          label={findLabel}
          noMatch={noMatch}
          items={items}
          onPick={(picked) => {
            setIsOpen(false);
            onValueChange(picked);
          }}
        />
      </Popover>
    </span>
  );
}
