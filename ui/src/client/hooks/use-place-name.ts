import { useGetConnection } from "@/client/api/generated/connection/connection";
import { System } from "@/client/api/generated/model";
import type { SchemaAddress } from "@/client/paths";
import { fileNameOf } from "@/client/systems";

export function usePlaceName(address?: SchemaAddress): string | undefined {
  const { data } = useGetConnection(address?.connectionId ?? "", { query: { enabled: address !== undefined } });
  if (!data) return undefined;
  if (data.system === System.sqlite) return fileNameOf(data.server);
  return data.capabilities?.schemas === false ? address?.database : address?.schema;
}
