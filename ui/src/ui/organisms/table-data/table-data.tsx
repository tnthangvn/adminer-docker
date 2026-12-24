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
  const columns = useListColumns(connectionId, database, schema, table);
  const connection = useGetConnection(connectionId);
  const failed = [columns, connection].find(({ error, data }) => error && !data);

  if (failed?.error) {
    return (
      <div className="flex flex-col gap-4 p-4 tablet:p-5">
        <RequestError
          error={failed.error}
          title={t("data.openFailed")}
          retrying={failed.isFetching}
          onRetry={() => failed.refetch()}
        />
        <Link to={tablesPath(connectionId, database, schema)} className="self-start text-link hover:underline">
          {t("data.backToTables")}
        </Link>
      </div>
    );
  }

  if (!columns.data || !connection.data) {
    return (
      <div role="status" aria-label={t("app.loading")} className="flex flex-1 flex-col gap-5 p-4 tablet:p-5">
        <Skeleton className="h-4 w-48" />
        {Array.from({ length: 10 }, (_, index) => (
          <Skeleton key={index} className="w-full" />
        ))}
      </div>
    );
  }

  const layoutName = [connection.data.server, database, schema, table].join("/");
  return <TableDataView address={address} connection={connection.data} info={columns.data} layoutName={layoutName} />;
}
