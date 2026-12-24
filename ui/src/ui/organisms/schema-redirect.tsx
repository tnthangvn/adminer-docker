import { useTranslation } from "react-i18next";
import { Link, Navigate } from "react-router";
import { useListSchemas } from "@/client/api/generated/browse/browse";
import { databasesPath, tablesPath } from "@/client/paths";
import { EmptyState } from "@/ui/molecules/empty-state";
import { RequestError } from "@/ui/organisms/request-error";
import { TableListView } from "@/ui/organisms/table-list-view";

export function SchemaRedirect({ connectionId, database }: { connectionId: string; database: string }) {
  const { t } = useTranslation();
  const { data, error, isFetching, refetch } = useListSchemas(connectionId, database);

  if (error) {
    return (
      <div className="p-4 tablet:p-5">
        <RequestError
          error={error}
          title={t("browse.schemas.loadFailed")}
          retrying={isFetching}
          onRetry={() => refetch()}
        />
      </div>
    );
  }

  if (!data) return <TableListView />;

  const schema = data.find(({ isDefault }) => isDefault) ?? data[0];
  if (schema) return <Navigate to={tablesPath(connectionId, database, schema.name)} replace />;

  return (
    <div className="p-4 tablet:p-5">
      <EmptyState
        title={t("browse.schemas.empty")}
        action={
          <Link to={databasesPath(connectionId)} className="text-link hover:underline">
            {t("browse.schemas.chooseDatabase")}
          </Link>
        }
      >
        {t("browse.schemas.emptyHint")}
      </EmptyState>
    </div>
  );
}
