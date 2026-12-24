import { QueryCache, QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ThemeProvider } from "next-themes";
import { useState, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { errorCodeOf } from "@/client/api/error-code";

export type ConnectState = { connectionEnded?: boolean } | null;

export function AppProviders({ children }: { children: ReactNode }) {
  const navigate = useNavigate();
  const [queryClient] = useState(
    () =>
      new QueryClient({
        queryCache: new QueryCache({
          onError: (error) => {
            if (errorCodeOf(error) !== "CONNECTION.NOT_FOUND") return;
            void navigate("/", { replace: true, state: { connectionEnded: true } satisfies ConnectState });
          },
        }),
        defaultOptions: { queries: { networkMode: "always", retry: false }, mutations: { networkMode: "always" } },
      }),
  );

  return (
    <ThemeProvider attribute="class" defaultTheme="system" scriptProps={{ type: "application/json" }}>
      <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
    </ThemeProvider>
  );
}
