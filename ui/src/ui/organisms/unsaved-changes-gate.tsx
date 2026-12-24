import { useMemo, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useBlocker } from "react-router";
import { UnsavedChangesContext, type LosesChanges, type UnsavedChanges } from "@/client/hooks/use-unsaved-changes";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";

const askBrowser = (event: BeforeUnloadEvent) => event.preventDefault();
const always = () => true;

export function UnsavedChangesGate({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  const isDirty = useRef(false);
  const isLosing = useRef<LosesChanges>(always);
  const [waiting, setWaiting] = useState<{ action: () => void }>();
  const blocker = useBlocker(
    ({ currentLocation, nextLocation }) => isDirty.current && isLosing.current(currentLocation, nextLocation),
  );
  const isBlocked = blocker.state === "blocked";

  const changes = useMemo<UnsavedChanges>(
    () => ({
      setDirty: (next, losesChanges = always) => {
        isDirty.current = next;
        isLosing.current = losesChanges;
        if (next) window.addEventListener("beforeunload", askBrowser);
        else window.removeEventListener("beforeunload", askBrowser);
      },
      guard: (action) => {
        if (isDirty.current) setWaiting({ action });
        else action();
      },
    }),
    [],
  );

  const discard = () => {
    changes.setDirty(false);
    setWaiting(undefined);
    if (isBlocked) blocker.proceed();
    else waiting?.action();
  };
  const keep = () => {
    setWaiting(undefined);
    if (isBlocked) blocker.reset();
  };

  return (
    <UnsavedChangesContext value={changes}>
      {children}
      {(isBlocked || waiting) && (
        <ConfirmDialog
          title={t("data.discardTitle")}
          description={t("data.discardText")}
          action={t("data.discard")}
          cancel={t("data.cancel")}
          isDangerous
          onConfirm={discard}
          onCancel={keep}
        />
      )}
    </UnsavedChangesContext>
  );
}
