import { useTranslation } from "react-i18next";
import { useGetTableStructure } from "@/client/api/generated/schema/schema";
import type { TableAddress } from "@/client/paths";
import { RequestError } from "@/ui/organisms/request-error";
import { StructureView } from "@/ui/organisms/structure/structure-view";
import { TableHeading } from "@/ui/organisms/structure/table-heading";
import { Skeleton } from "@/ui/primitives/skeleton";

export function TableStructure({ address }: { address: TableAddress }) {
  const { t } = useTranslation();
  const { connectionId, database, schema, table } = address;
  const { data, error, isFetching, refetch } = useGetTableStructure(connectionId, database, schema, table);

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col [font-variant-ligatures:none]">
      <TableHeading address={address} current="structure" kind={data?.kind} />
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
