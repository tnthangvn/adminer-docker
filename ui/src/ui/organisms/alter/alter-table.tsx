import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import type { Structure } from "@/client/api/generated/model";
import { getGetTableStructureUrl, getTableStructure } from "@/client/api/generated/schema/schema";
import type { ApiError } from "@/client/api/request";
import { usePlaceName } from "@/client/hooks/use-place-name";
import { structurePath, type TableAddress } from "@/client/paths";
import { EmptyState } from "@/ui/molecules/empty-state";
import { TableEditor } from "@/ui/organisms/alter/table-editor";
import { RequestError } from "@/ui/organisms/request-error";
import type { SchemaAddress } from "@/client/paths";
import { Skeleton } from "@/ui/primitives/skeleton";

const TITLE = "shrink-0 truncate border-b border-edge px-4 py-3 text-lg font-semibold tablet:px-5";

export function NewTable({ address }: { address: SchemaAddress }) {
  const { t } = useTranslation();
  const connection = useGetConnection(address.connectionId);
  const place = usePlaceName(address);

  return (
    <>
      <h1 className={TITLE}>{place ? t("alter.newTitle", { schema: place }) : <Skeleton className="w-48" />}</h1>
      {connection.data ? (
        <TableEditor address={address} connection={connection.data} />
      ) : (
        <Waiting
          error={connection.error}
          isRetrying={connection.isFetching}
          onRetry={() => void connection.refetch()}
        />
      )}
    </>
  );
}

export function AlterTable({ address }: { address: TableAddress }) {
  const { t } = useTranslation();
  const { connectionId, database, schema, table } = address;
  const [reloaded, setReloaded] = useState<Structure[]>([]);
  const connection = useGetConnection(connectionId);
  const opened = useQuery<Structure, ApiError>({
    queryKey: ["alter", getGetTableStructureUrl(connectionId, database, schema, table)],
    queryFn: ({ signal }) => getTableStructure(connectionId, database, schema, table, { signal }),
    gcTime: 0,
    staleTime: Infinity,
  });
  const structure = reloaded.at(-1) ?? opened.data;
  const failed = opened.data ? connection : opened;

  return (
    <>
      <h1 title={table} className={TITLE}>
        {t("alter.title", { name: table })}
      </h1>
      {!structure || !connection.data ? (
        <Waiting error={failed.error} isRetrying={failed.isFetching} onRetry={() => void failed.refetch()} />
      ) : structure.kind === "table" || structure.kind === "partitionedTable" ? (
        <TableEditor
          key={reloaded.length}
          address={address}
          connection={connection.data}
          opened={{ name: table, structure }}
          onReload={(latest) => setReloaded([...reloaded, latest])}
        />
      ) : (
        <div className="p-4 tablet:p-5">
          <EmptyState
            title={t("alter.notAlterable")}
            action={
              <Link to={structurePath(address)} className="text-link hover:underline">
                {t("alter.backToStructure")}
              </Link>
            }
          >
            {t("alter.notAlterableHint")}
          </EmptyState>
        </div>
      )}
    </>
  );
}

type WaitingProps = { error: ApiError | null; isRetrying: boolean; onRetry: () => void };

function Waiting({ error, isRetrying, onRetry }: WaitingProps) {
  const { t } = useTranslation();
  if (error) {
    return (
      <div className="p-4 tablet:p-5">
        <RequestError error={error} title={t("structure.openFailed")} retrying={isRetrying} onRetry={onRetry} />
      </div>
    );
  }
  return (
    <div role="status" aria-label={t("app.loading")} className="flex flex-1 flex-col gap-5 p-4 tablet:p-5">
      {Array.from({ length: 8 }, (_, index) => (
        <Skeleton key={index} className="w-full" />
      ))}
    </div>
  );
}
