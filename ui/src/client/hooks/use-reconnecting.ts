import { useIsFetching } from "@tanstack/react-query";
import { useEffect } from "react";
import { getGetConnectionUrl, useGetConnection } from "@/client/api/generated/connection/connection";
import { useLasting } from "@/client/hooks/use-lasting";

const PROBE_AFTER = 500;
const SHOW_AFTER = 1000;

export function useReconnecting(connectionId: string): boolean {
  const { isFetching, refetch } = useGetConnection(connectionId);
  const waiting = useIsFetching({
    predicate: ({ queryKey }) => String(queryKey[0]).startsWith(`${getGetConnectionUrl(connectionId)}/`),
  });
  const isSlow = useLasting(waiting > 0, PROBE_AFTER);

  useEffect(() => {
    if (isSlow) void refetch({ cancelRefetch: false });
  }, [isSlow, refetch]);

  return useLasting(isFetching, SHOW_AFTER);
}
