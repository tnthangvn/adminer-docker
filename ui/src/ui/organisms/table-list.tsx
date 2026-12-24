import { useTranslation } from "react-i18next";
import { useListTables } from "@/client/api/generated/browse/browse";
import { RequestError } from "@/ui/organisms/request-error";
import { TableListView } from "@/ui/organisms/table-list-view";

type TableListProps = { connectionId: string; database: string; schema: string };

export function TableList({ connectionId, database, schema }: TableListProps) {
  const { t } = useTranslation();
  const { data, error, isFetching, refetch } = useListTables(connectionId, database, schema);

  if (error) {
    return (
      <div className="p-4 tablet:p-5">
        <RequestError
          error={error}
          title={t("browse.tables.loadFailed")}
          retrying={isFetching}
          onRetry={() => refetch()}
        />
      </div>
    );
  }

  return <TableListView schema={schema} tables={data} />;
}
