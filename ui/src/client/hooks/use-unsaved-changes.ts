import { createContext, useContext, useEffect } from "react";
import type { Location } from "react-router";

export type LosesChanges = (from: Location, to: Location) => boolean;

export type UnsavedChanges = {
  setDirty: (isDirty: boolean, losesChanges?: LosesChanges) => void;
  guard: (action: () => void) => void;
};

export const UnsavedChangesContext = createContext<UnsavedChanges>({
  setDirty: () => {},
  guard: (action) => action(),
});

export function useUnsavedChanges(): UnsavedChanges {
  const changes = useContext(UnsavedChangesContext);
  const { setDirty } = changes;
  useEffect(() => () => setDirty(false), [setDirty]);
  return changes;
}
