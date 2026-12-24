import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { useGetTableStructure } from "@/client/api/generated/schema/schema";
import { alterTablePath, type TableAddress } from "@/client/paths";
import { RequestError } from "@/ui/organisms/request-error";
import { StructureView } from "@/ui/organisms/structure/structure-view";
import { TableHeading } from "@/ui/organisms/structure/table-heading";
import { Skeleton } from "@/ui/primitives/skeleton";

export function TableStructure({ address }: { address: TableAddress }) {
  const { t } = useTranslation();
  const { connectionId, database, schema, table } = address;
  const { data, error, isFetching, refetch } = useGetTableStructure(connectionId, database, schema, table);
  const { data: connection } = useGetConnection(connectionId);
  const canAlter = connection?.capabilities?.alter && (data?.kind === "table" || data?.kind === "partitionedTable");

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col [font-variant-ligatures:none]">
      <TableHeading address={address} current="structure" kind={data?.kind}>
        {canAlter && (
          <Link
            to={alterTablePath(address)}
            className="flex h-11 shrink-0 items-center text-link hover:underline tablet:text-xs desktop:h-9"
          >
            {t("alter.alter")}
          </Link>
        )}
      </TableHeading>
      {error ? (
        <div className="p-4 tablet:p-5">
          <RequestError
            error={error}
            title={t("structure.openFailed")}
            retrying={isFetching}
            onRetry={() => void refetch()}
          />
        </div>
      ) : data ? (
        <StructureView address={address} structure={data} />
      ) : (
        <div role="status" aria-label={t("app.loading")} className="flex flex-1 flex-col gap-5 p-4 tablet:p-5">
          {Array.from({ length: 10 }, (_, index) => (
            <Skeleton key={index} className="w-full" />
          ))}
        </div>
      )}
    </div>
  );
}
