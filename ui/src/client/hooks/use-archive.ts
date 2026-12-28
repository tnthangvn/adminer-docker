import { useQuery } from "@tanstack/react-query";
import type { ArchiveContents } from "@/client/api/generated/model";
import { getReadArchiveUrl, readArchive } from "@/client/api/generated/transfer/transfer";
import type { ApiError } from "@/client/api/request";
import type { SchemaAddress } from "@/client/paths";
import { mayBeArchive, readStart } from "@/client/transfer/archive-file";

export function useArchive({ connectionId, database }: SchemaAddress, file: File | null) {
  return useQuery<ArchiveContents | null, ApiError>({
    queryKey: [getReadArchiveUrl(connectionId, database), file?.name, file?.size, file?.lastModified],
    queryFn: async ({ signal }) => {
      if (!file || !(await mayBeArchive(file))) return null;
      return readStart(file, async (part) => {
        const { archive } = await readArchive(connectionId, database, part, { signal });
        return archive ?? null;
      });
    },
    enabled: file !== null,
    gcTime: 0,
    retry: false,
  });
}
