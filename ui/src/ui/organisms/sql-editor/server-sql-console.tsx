import { useTranslation } from "react-i18next";
import { Navigate, useNavigate, useSearchParams } from "react-router";
import { useListDatabases, useListSchemas } from "@/client/api/generated/browse/browse";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { System } from "@/client/api/generated/model";
import { useGetQueryPlace } from "@/client/api/generated/query/query";
import { useSuggestedTables } from "@/client/hooks/use-suggested-tables";
import { databasesPath, serverSqlPath } from "@/client/paths";
import { RunPlace } from "@/ui/organisms/sql-editor/run-place";
import { SqlRunner } from "@/ui/organisms/sql-editor/sql-runner";

export function ServerSqlConsole({ connectionId }: { connectionId: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const chosen = searchParams.get("database") || undefined;
  const { data: connection } = useGetConnection(connectionId);
  const runsSql = connection?.capabilities?.serverSql === true;
  const databases = useListDatabases(connectionId, { query: { enabled: runsSql } });
  const place = useGetQueryPlace(connectionId, { query: { enabled: runsSql } });
  const database = chosen ?? place.data?.database ?? undefined;
  const schemas = useListSchemas(connectionId, database ?? "", {
    query: { enabled: runsSql && database !== undefined },
  });
  const schema = schemas.data?.find(({ isDefault }) => isDefault)?.name;
  const tables = useSuggestedTables({ connectionId, database, schema });

  if (!connection) return null;
  if (!runsSql) return <Navigate replace to={databasesPath(connectionId)} />;

  const hasDefault = connection.system === System.postgresql;
  const home = place.data?.database;
  return (
    <SqlRunner
      connection={connection}
      target={{ connectionId, database }}
      scope={`${[connection.via, connection.server].filter(Boolean).join("/")}/`}
      place={(connection.capabilities?.schemas ? schema : database) ?? ""}
      tables={tables}
      header={(isBusy) => (
        <RunPlace
          chosen={chosen}
          standard={
            !hasDefault
              ? t("query.place.none")
              : home
                ? t("query.place.default", { name: home })
                : t("query.place.defaultUnknown")
          }
          runsOn={database}
          hint={hasDefault ? (place.isError ? t("query.place.failed") : undefined) : t("query.place.useHint")}
          databases={databases.data?.map(({ name }) => name) ?? []}
          isDisabled={isBusy}
          onChoose={(name) => void navigate(serverSqlPath(connectionId, name), { replace: true })}
        />
      )}
    />
  );
}
