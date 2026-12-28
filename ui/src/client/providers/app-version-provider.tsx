import { useEffect, useMemo, useState, type ReactNode } from "react";
import { useGetHealth } from "@/client/api/generated/setting/setting";
import { AppVersionContext } from "@/client/hooks/use-app-version";
import { usePasswordRequired } from "@/client/hooks/use-password-required";

const SHORTEST_GAP = 60_000;
const CHECK_INTERVAL = 5 * 60_000;

export function AppVersionProvider({ children }: { children: ReactNode }) {
  const isPasswordRequired = usePasswordRequired();
  const { data, refetch } = useGetHealth({ query: { enabled: !isPasswordRequired, refetchOnWindowFocus: false } });
  const [seen, setSeen] = useState<{ loaded: string; current: string }>();
  const answered = data?.version;
  if (answered && answered !== seen?.current) setSeen({ loaded: seen?.loaded ?? answered, current: answered });

  useEffect(() => {
    if (isPasswordRequired) return;
    let askedAt = Date.now();
    const check = () => {
      if (Date.now() - askedAt < SHORTEST_GAP) return;
      askedAt = Date.now();
      void refetch();
    };
    const timer = setInterval(check, CHECK_INTERVAL);
    window.addEventListener("focus", check);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", check);
    };
  }, [isPasswordRequired, refetch]);

  const state = useMemo(
    () => ({ version: seen?.current, isOutdated: seen !== undefined && seen.current !== seen.loaded }),
    [seen],
  );

  return <AppVersionContext value={state}>{children}</AppVersionContext>;
}
