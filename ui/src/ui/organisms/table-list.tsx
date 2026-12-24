import { useTranslation } from "react-i18next";
import { useListTables } from "@/client/api/generated/browse/browse";
import { useGetSchemaGraph } from "@/client/api/generated/schema/schema";
import { RequestError } from "@/ui/organisms/request-error";
import { TableListView, type SchemaAddress } from "@/ui/organisms/table-list-view";

export function TableList({ connectionId, database, schema }: SchemaAddress) {
  const { t } = useTranslation();
  const { data, error, isFetching, refetch } = useListTables(connectionId, database, schema);
  const graph = useGetSchemaGraph(connectionId, database, schema);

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

  return (
    <TableListView
      address={{ connectionId, database, schema }}
      tables={data}
      graph={graph.data}
      hasNoGraph={graph.isError}
    />
  );
}
