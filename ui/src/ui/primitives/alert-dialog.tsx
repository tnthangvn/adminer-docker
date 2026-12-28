import * as Dialog from "@radix-ui/react-alert-dialog";
import type { ReactNode } from "react";
import { cn } from "@/ui/utils";

type AlertDialogProps = {
  title: string;
  description: string;
  fullScreen?: boolean;
  onCancel?: () => void;
  children: ReactNode;
};

export function AlertDialog({ title, description, fullScreen, onCancel, children }: AlertDialogProps) {
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onCancel?.()}>
      <Dialog.Portal>
        <Dialog.Overlay
          className={cn(
            "fixed inset-0 z-30 flex justify-center overflow-auto px-4 py-5 tablet:items-center",
            fullScreen ? "bg-ink" : "items-center bg-black/50",
          )}
        >
          <Dialog.Content className="flex w-full max-w-[440px] flex-col gap-4 self-start rounded-lg border border-edge bg-panel p-5 text-fg outline-none tablet:self-center tablet:p-6">
            <div className="flex flex-col gap-1.5">
              <Dialog.Title className="text-xl font-semibold wrap-anywhere">{title}</Dialog.Title>
              <Dialog.Description className="text-muted">{description}</Dialog.Description>
            </div>
            {children}
          </Dialog.Content>
        </Dialog.Overlay>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

export const AlertDialogCancel = Dialog.Cancel;
