import { MutationCache, QueryCache, QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ThemeProvider } from "next-themes";
import { useMemo, useState, type ReactNode } from "react";
import { matchPath, useNavigate } from "react-router";
import { errorCodeOf } from "@/client/api/error-code";
import type { ApiError } from "@/client/api/request";
import { PasswordNeededContext } from "@/client/hooks/use-password-needed";
import { AppVersionProvider } from "@/client/providers/app-version-provider";

export type ConnectState = { connectionEnded?: boolean } | null;

const openConnectionId = () => matchPath("/:area/:connectionId/*", location.pathname)?.params.connectionId ?? null;

export function AppProviders({ children }: { children: ReactNode }) {
  const navigate = useNavigate();
  const [passwordNeededFor, setPasswordNeededFor] = useState<string | null>(null);
  const [queryClient] = useState(() => {
    const askForPassword = (error: ApiError) => {
      if (errorCodeOf(error) === "CONNECTION.PASSWORD_NEEDED") setPasswordNeededFor(openConnectionId());
    };
    return new QueryClient({
      queryCache: new QueryCache({
        onError: (error) => {
          askForPassword(error);
          if (errorCodeOf(error) !== "CONNECTION.NOT_FOUND") return;
          void navigate("/", { replace: true, state: { connectionEnded: true } satisfies ConnectState });
        },
      }),
      mutationCache: new MutationCache({ onError: askForPassword }),
      defaultOptions: { queries: { networkMode: "always", retry: false }, mutations: { networkMode: "always" } },
    });
  });
  const passwordNeeded = useMemo(
    () => ({ connectionId: passwordNeededFor, clear: () => setPasswordNeededFor(null) }),
    [passwordNeededFor],
  );

  return (
    <ThemeProvider attribute="class" defaultTheme="system" scriptProps={{ type: "application/json" }}>
      <QueryClientProvider client={queryClient}>
        <AppVersionProvider>
          <PasswordNeededContext value={passwordNeeded}>{children}</PasswordNeededContext>
        </AppVersionProvider>
      </QueryClientProvider>
    </ThemeProvider>
  );
}
