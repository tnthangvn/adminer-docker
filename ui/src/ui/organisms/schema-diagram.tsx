import { useTranslation } from "react-i18next";
import { useNavigate, useSearchParams } from "react-router";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { useGetSchemaGraph } from "@/client/api/generated/schema/schema";
import { structurePath, tablePath } from "@/client/paths";
import { RequestError } from "@/ui/organisms/request-error";
import { SchemaCanvas } from "@/ui/organisms/schema-canvas/schema-canvas";
import type { SchemaAddress } from "@/ui/organisms/table-list-view";
import { Skeleton } from "@/ui/primitives/skeleton";

export function SchemaDiagram({ connectionId, database, schema }: SchemaAddress) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const { data, error, isFetching, refetch } = useGetSchemaGraph(connectionId, database, schema, {
    query: { refetchOnWindowFocus: false },
  });
  const { data: connection, isPending } = useGetConnection(connectionId);

  if (error) {
    return (
      <div className="p-4 tablet:p-5">
        <RequestError
          error={error}
          title={t("schema.loadFailed")}
          retrying={isFetching}
          onRetry={() => void refetch()}
        />
      </div>
    );
  }

  if (!data || isPending) {
    return (
      <div role="status" aria-label={t("app.loading")} className="flex flex-1 flex-col gap-5 p-4 tablet:p-5">
        <Skeleton className="h-8 w-64" />
        <div aria-hidden className="grid flex-1 grid-cols-2 gap-5 tablet:grid-cols-3 desktop:grid-cols-5">
          {Array.from({ length: 10 }, (_, index) => (
            <Skeleton key={index} className="h-full min-h-20" />
          ))}
        </div>
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1">
      <h1 className="sr-only">{t("schema.canvas")}</h1>
      <SchemaCanvas
        graph={data}
        schema={schema}
        viewName={[connection?.server ?? connectionId, database, schema].join("/")}
        initialTable={searchParams.get("table")}
        onOpenTable={(table, view) => {
          const pathOf = view === "data" ? tablePath : structurePath;
          void navigate(pathOf({ connectionId, database, schema, table }));
        }}
      />
    </div>
  );
}
