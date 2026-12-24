import { useGetConnection } from "@/client/api/generated/connection/connection";

export function useHasSchemas(connectionId?: string): boolean {
  const { data } = useGetConnection(connectionId ?? "", { query: { enabled: connectionId !== undefined } });
  return data?.capabilities?.schemas !== false;
}
