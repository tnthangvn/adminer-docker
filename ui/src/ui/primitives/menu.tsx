import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { Check } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "@/ui/utils";

const ITEM =
  "flex h-11 items-center gap-2 rounded-[4px] px-2.5 text-sm text-fg outline-none select-none data-disabled:opacity-60 data-highlighted:bg-raise tablet:h-10 tablet:text-[13px] desktop:h-7 desktop:text-xs";

type MenuProps = {
  trigger: ReactNode;
  children: ReactNode;
  align?: "start" | "end";
  onOpenChange?: (open: boolean) => void;
};

export function Menu({ trigger, children, align = "start", onOpenChange }: MenuProps) {
  return (
    <Dropdown.Root modal={false} onOpenChange={onOpenChange}>
      <Dropdown.Trigger asChild>{trigger}</Dropdown.Trigger>
      <Dropdown.Portal>
        <Dropdown.Content
          align={align}
          sideOffset={8}
          collisionPadding={8}
          className="z-20 max-h-(--radix-dropdown-menu-content-available-height) max-w-[min(360px,calc(100vw-16px))] min-w-[200px] overflow-auto rounded-[7px] border border-edge bg-panel p-1 shadow-lg"
        >
          {children}
        </Dropdown.Content>
      </Dropdown.Portal>
    </Dropdown.Root>
  );
}

export function MenuItem({ className, ...props }: ComponentProps<typeof Dropdown.Item>) {
  return <Dropdown.Item className={cn(ITEM, className)} {...props} />;
}

export const MenuRadioGroup = Dropdown.RadioGroup;

export function MenuRadioItem({ className, children, ...props }: ComponentProps<typeof Dropdown.RadioItem>) {
  return (
    <Dropdown.RadioItem className={cn(ITEM, className)} {...props}>
      <span className="flex size-3.5 shrink-0">
        <Dropdown.ItemIndicator>
          <Check aria-hidden className="size-3.5 text-here" />
        </Dropdown.ItemIndicator>
      </span>
      {children}
    </Dropdown.RadioItem>
  );
}

export function MenuLabel({ className, ...props }: ComponentProps<typeof Dropdown.Label>) {
  return <Dropdown.Label className={cn("px-2.5 py-1.5 text-xs text-muted", className)} {...props} />;
}

export function MenuSeparator() {
  return <Dropdown.Separator className="-mx-1 my-1 h-px bg-edge" />;
}
