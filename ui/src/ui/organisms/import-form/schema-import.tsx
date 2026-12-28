import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useListTables } from "@/client/api/generated/browse/browse";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { System } from "@/client/api/generated/model";
import { useArchive } from "@/client/hooks/use-archive";
import { useErrorText } from "@/client/hooks/use-error-text";
import { useImport } from "@/client/hooks/use-import";
import { usePlaceName } from "@/client/hooks/use-place-name";
import type { SchemaAddress } from "@/client/paths";
import { formatOf } from "@/ui/organisms/import-form/import-file";
import { type ArchiveStatus, ImportForm, type ImportStatus } from "@/ui/organisms/import-form/import-form";

export function SchemaImport({ address }: { address: SchemaAddress }) {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const { data: tables } = useListTables(address.connectionId, address.database, address.schema);
  const { data: connection } = useGetConnection(address.connectionId);
  const place = usePlaceName(address);
  const [file, setFile] = useState<File | null>(null);
  const contents = useArchive(address, file && formatOf(file.name) === "sql" ? file : null);
  const { isPending, isCancelled, sentBytes, error, result, request, start, cancel, reset } = useImport(address);

  const inTransaction = request?.kind !== "sql" || request.transaction;
  let status: ImportStatus = { state: "idle" };
  if (isPending) status = { state: "running", sentBytes };
  else if (result)
    status = {
      state: "done",
      result,
      isUndone: inTransaction && "failed" in result && result.failed > 0 && !result.archive?.committed,
    };
  else if (error && isCancelled) {
    status = { state: "failed", message: t(`transfer.import.${inTransaction ? "cancelled" : "cancelledPartly"}`) };
  } else if (error) {
    const { message: detail, progress } = error.info?.error ?? {};
    status = { state: "failed", message: errorText(error), detail, progress };
  }

  let archive: ArchiveStatus = { state: "none" };
  const refusal = contents.error?.info?.error;
  if (contents.data) archive = { state: "read", contents: contents.data };
  else if (contents.isLoading) archive = { state: "reading" };
  else if (contents.error && refusal?.code.startsWith("IMPORT."))
    archive = { state: "refused", message: errorText(contents.error), detail: refusal.message };

  if (!place) return null;

  return (
    <ImportForm
      place={place}
      database={address.database}
      archive={archive}
      commitsItself={connection?.system === System.mysql}
      tables={(tables ?? [])
        .filter(({ kind }) => kind !== "view" && kind !== "materializedView")
        .map(({ name }) => name)}
      status={status}
      onImport={start}
      onCancel={cancel}
      onEdit={reset}
      onChoose={(next) => {
        reset();
        setFile(next);
      }}
    />
  );
}
