import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { useListColumns } from "@/client/api/generated/browse/browse";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { tablesPath, type TableAddress } from "@/client/paths";
import { RequestError } from "@/ui/organisms/request-error";
import { TableDataView } from "@/ui/organisms/table-data/table-data-view";
import { Skeleton } from "@/ui/primitives/skeleton";

export function TableData({ address }: { address: TableAddress }) {
  const { t } = useTranslation();
  const { connectionId, database, schema, table } = address;
  const { data, error, isFetching, refetch } = useListColumns(connectionId, database, schema, table);
  const { data: connection, isPending } = useGetConnection(connectionId);

  if (error) {
    return (
      <div className="flex flex-col gap-4 p-4 tablet:p-5">
        <RequestError error={error} title={t("data.openFailed")} retrying={isFetching} onRetry={() => refetch()} />
        <Link to={tablesPath(connectionId, database, schema)} className="self-start text-link hover:underline">
          {t("data.backToTables")}
        </Link>
      </div>
    );
  }

  if (!data || isPending) {
    return (
      <div role="status" aria-label={t("app.loading")} className="flex flex-1 flex-col gap-5 p-4 tablet:p-5">
        <Skeleton className="h-4 w-48" />
        {Array.from({ length: 10 }, (_, index) => (
          <Skeleton key={index} className="w-full" />
        ))}
      </div>
    );
  }

  const layoutName = [connection?.server ?? connectionId, database, schema, table].join("/");
  return <TableDataView address={address} info={data} layoutName={layoutName} />;
}
