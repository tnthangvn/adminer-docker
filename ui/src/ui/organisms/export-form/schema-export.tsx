import { useGetConnection } from "@/client/api/generated/connection/connection";
import { useTranslation } from "react-i18next";
import { useLocation } from "react-router";
import { useListTables } from "@/client/api/generated/browse/browse";
import { useErrorText } from "@/client/hooks/use-error-text";
import { useHasSchemas } from "@/client/hooks/use-has-schemas";
import { useDatabaseName, usePlaceName } from "@/client/hooks/use-place-name";
import { useExport } from "@/client/hooks/use-export";
import type { SchemaAddress } from "@/client/paths";
import { datedExportFileName } from "@/client/transfer/export-file-name";
import { DumpNotes } from "@/ui/organisms/export-form/dump-notes";
import { ExportForm, type ExportStatus } from "@/ui/organisms/export-form/export-form";
import { RequestError } from "@/ui/organisms/request-error";
import { Skeleton } from "@/ui/primitives/skeleton";

export type ExportPageState = { tables: string[] } | null;

export function SchemaExport({ address }: { address: SchemaAddress }) {
  const { connectionId, database, schema } = address;
  const { t } = useTranslation();
  const errorText = useErrorText();
  const state = useLocation().state as ExportPageState;
  const tables = useListTables(connectionId, database, schema);
  const hasSchemas = useHasSchemas(connectionId);
  const canDump = useGetConnection(connectionId).data?.capabilities?.dump === true;
  const place = usePlaceName(address);
  const databaseName = useDatabaseName(address);
  const { bytes, saved, error, start, cancel, reset } = useExport(connectionId, database);

  if (tables.error) {
    return (
      <div className="p-4 tablet:p-5">
        <RequestError
          error={tables.error}
          title={t("browse.tables.loadFailed")}
          retrying={tables.isFetching}
          onRetry={() => void tables.refetch()}
        />
      </div>
    );
  }
  if (!tables.data || !place || !databaseName) {
    return (
      <div role="status" aria-label={t("app.loading")} className="flex flex-col gap-4 p-4 tablet:p-5">
        <Skeleton className="w-48" />
        <Skeleton className="h-40 max-w-[640px]" />
      </div>
    );
  }

  let status: ExportStatus = { state: "idle" };
  if (bytes !== undefined) status = { state: "running", bytes };
  else if (saved) status = { state: "done", fileName: saved.name, bytes: saved.bytes };
  else if (error) {
    const message = error.reason ? t(`transfer.export.${error.reason}`) : errorText(error);
    status = { state: "failed", message, detail: error.info?.error?.message };
  }

  return (
    <ExportForm
      schema={schema}
      place={place}
      database={databaseName}
      hasSchemas={hasSchemas}
      tables={tables.data}
      initialTables={state?.tables}
      status={status}
      dumpNotes={
        canDump ? (scope) => <DumpNotes connectionId={connectionId} database={database} scope={scope} /> : undefined
      }
      onExport={(request) => start(request, datedExportFileName(request, databaseName, new Date()))}
      onCancel={cancel}
      onEdit={reset}
    />
  );
}
