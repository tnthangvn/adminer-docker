import { keepPreviousData, useQuery } from "@tanstack/react-query";
import type { ExportScope, LeftOut } from "@/client/api/generated/model";
import { getListLeftOutUrl, listLeftOut } from "@/client/api/generated/transfer/transfer";
import type { ApiError } from "@/client/api/request";

export function useLeftOut(connectionId: string, database: string, scope: ExportScope) {
  return useQuery<LeftOut, ApiError>({
    queryKey: [getListLeftOutUrl(connectionId, database), scope],
    queryFn: ({ signal }) => listLeftOut(connectionId, database, scope, { signal }),
    enabled: scope.tables?.length !== 0,
    placeholderData: keepPreviousData,
    gcTime: 0,
    retry: false,
  });
}
