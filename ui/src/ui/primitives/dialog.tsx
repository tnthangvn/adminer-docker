import * as Radix from "@radix-ui/react-alert-dialog";
import { type ReactNode, useState } from "react";

type DialogProps = {
  label: string;
  description: string;
  onClose: () => void;
  onOpened: () => void;
  onReturnLost: () => void;
  children: ReactNode;
};

export function Dialog({ label, description, onClose, onOpened, onReturnLost, children }: DialogProps) {
  const [before] = useState(() => document.activeElement);
  const giveBackFocus = () => {
    if (before instanceof HTMLElement && before.isConnected && before !== document.body) {
      before.focus({ preventScroll: true });
    } else onReturnLost();
  };

  return (
    <Radix.Root open onOpenChange={(open) => !open && onClose()}>
      <Radix.Portal>
        <Radix.Overlay className="fixed inset-0 z-30 bg-black/50" onClick={(event) => event.detail < 2 && onClose()} />
        <Radix.Content
          role="dialog"
          aria-modal
          onOpenAutoFocus={onOpened}
          onCloseAutoFocus={giveBackFocus}
          className="fixed inset-0 z-30 flex flex-col overflow-hidden bg-panel text-fg outline-none tablet:inset-4 tablet:rounded-lg tablet:border tablet:border-edge desktop:inset-x-[max(24px,calc(50vw-800px))] desktop:inset-y-6"
        >
          <Radix.Title className="sr-only">{label}</Radix.Title>
          <Radix.Description className="sr-only">{description}</Radix.Description>
          {children}
        </Radix.Content>
      </Radix.Portal>
    </Radix.Root>
  );
}
