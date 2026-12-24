import { readStored, writeStored } from "@/client/storage";

export type Place = { x: number; y: number; k: number; width: number; height: number };
export type SavedView = { allColumns: boolean; showShared: boolean; place: Place | null };

const storageKey = (name: string) => `schemaView:${name}`;

function toPlace(value: Partial<Place> | null | undefined): Place | null {
  const { x, y, k, width, height } = value ?? {};
  return [x, y, k, width, height].every(Number.isFinite) && k! > 0 ? ({ x, y, k, width, height } as Place) : null;
}

export function readSavedView(name: string): SavedView {
  try {
    const { allColumns, showShared, place } = JSON.parse(readStored("localStorage", storageKey(name)) ?? "{}");
    return { allColumns: allColumns === true, showShared: showShared === true, place: toPlace(place) };
  } catch {
    return { allColumns: false, showShared: false, place: null };
  }
}

export function writeSavedView(name: string, changes: Partial<SavedView>) {
  writeStored("localStorage", storageKey(name), JSON.stringify({ ...readSavedView(name), ...changes }));
}
