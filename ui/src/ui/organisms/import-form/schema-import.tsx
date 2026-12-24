import { useTranslation } from "react-i18next";
import { useListTables } from "@/client/api/generated/browse/browse";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { System } from "@/client/api/generated/model";
import { useErrorText } from "@/client/hooks/use-error-text";
import { useImport } from "@/client/hooks/use-import";
import { usePlaceName } from "@/client/hooks/use-place-name";
import type { SchemaAddress } from "@/client/paths";
import { ImportForm, type ImportStatus } from "@/ui/organisms/import-form/import-form";

export function SchemaImport({ address }: { address: SchemaAddress }) {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const { data: tables } = useListTables(address.connectionId, address.database, address.schema);
  const { data: connection } = useGetConnection(address.connectionId);
  const place = usePlaceName(address);
  const { isPending, isCancelled, sentBytes, error, result, request, start, cancel, reset } = useImport(address);

  const inTransaction = request?.kind !== "sql" || request.transaction;
  let status: ImportStatus = { state: "idle" };
  if (isPending) status = { state: "running", sentBytes };
  else if (result)
    status = { state: "done", result, isUndone: inTransaction && "failed" in result && result.failed > 0 };
  else if (error && isCancelled) {
    status = { state: "failed", message: t(`transfer.import.${inTransaction ? "cancelled" : "cancelledPartly"}`) };
  } else if (error) {
    const { message: detail, progress } = error.info?.error ?? {};
    status = { state: "failed", message: errorText(error), detail, progress };
  }

  if (!place) return null;

  return (
    <ImportForm
      place={place}
      commitsItself={connection?.system === System.mysql}
      tables={(tables ?? [])
        .filter(({ kind }) => kind !== "view" && kind !== "materializedView")
        .map(({ name }) => name)}
      status={status}
      onImport={start}
      onCancel={cancel}
      onReset={reset}
    />
  );
}
