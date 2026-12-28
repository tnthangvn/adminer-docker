import * as Radix from "@radix-ui/react-popover";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "@/ui/utils";

type PopoverProps = Omit<ComponentProps<typeof Radix.Content>, "children"> & {
  label: string;
  trigger?: ReactNode;
  anchor?: { contextElement?: Element; getBoundingClientRect: () => DOMRect };
  open: boolean;
  onOpenChange: (open: boolean) => void;
  children: ReactNode;
};

export function Popover({
  label,
  trigger,
  anchor,
  open,
  onOpenChange,
  className,
  children,
  ...contentProps
}: PopoverProps) {
  return (
    <Radix.Root open={open} onOpenChange={onOpenChange}>
      {trigger && <Radix.Trigger asChild>{trigger}</Radix.Trigger>}
      {anchor && <Radix.Anchor virtualRef={{ current: anchor }} />}
      <Radix.Portal>
        <Radix.Content
          aria-label={label}
          align="start"
          sideOffset={6}
          collisionPadding={8}
          className={cn(
            "z-20 flex max-h-(--radix-popover-content-available-height) w-[300px] max-w-[calc(100vw-16px)] flex-col overflow-auto rounded-[7px] border border-edge bg-panel text-fg shadow-lg outline-none [font-variant-ligatures:none]",
            className,
          )}
          {...contentProps}
        >
          {children}
        </Radix.Content>
      </Radix.Portal>
    </Radix.Root>
  );
}
