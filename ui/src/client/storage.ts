type StorageName = "localStorage" | "sessionStorage";

export function readStored(storage: StorageName, key: string): string | null {
  try {
    return window[storage].getItem(key);
  } catch {
    return null;
  }
}

export function removeStored(storage: StorageName, key: string) {
  try {
    window[storage].removeItem(key);
  } catch {
    return;
  }
}

export function writeStored(storage: StorageName, key: string, value: string) {
  try {
    window[storage].setItem(key, value);
  } catch {
    return;
  }
}
