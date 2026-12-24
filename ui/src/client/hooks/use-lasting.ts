import { useEffect, useState } from "react";

export function useLasting(active: boolean, milliseconds: number): boolean {
  const [lasting, setLasting] = useState(false);

  useEffect(() => {
    if (!active) return;
    const timer = setTimeout(() => setLasting(true), milliseconds);
    return () => {
      clearTimeout(timer);
      setLasting(false);
    };
  }, [active, milliseconds]);

  return active && lasting;
}
