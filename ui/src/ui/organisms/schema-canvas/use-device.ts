import { useSyncExternalStore } from "react";

export type Device = "phone" | "tablet" | "desktop";

function subscribe(listener: () => void) {
  window.addEventListener("resize", listener);
  return () => window.removeEventListener("resize", listener);
}

function currentDevice(): Device {
  return window.innerWidth < 700 ? "phone" : window.innerWidth < 1100 ? "tablet" : "desktop";
}

export function useDevice(): Device {
  return useSyncExternalStore(subscribe, currentDevice);
}
