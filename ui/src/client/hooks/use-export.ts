import type { ExportRequest } from "@/client/api/generated/model";
import { getExportTablesUrl } from "@/client/api/generated/transfer/transfer";
import { useDownload } from "@/client/hooks/use-download";
import { exportFileName } from "@/client/transfer/export-file-name";

export function useExport(connectionId: string, database: string) {
  const { start, ...download } = useDownload();
  return {
    ...download,
    start: (request: ExportRequest, place?: string) =>
      start({
        name: exportFileName(request, place),
        url: getExportTablesUrl(connectionId, database),
        init: {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(request),
        },
      }),
  };
}
