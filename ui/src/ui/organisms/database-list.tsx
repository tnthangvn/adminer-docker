import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { useListDatabases } from "@/client/api/generated/browse/browse";
import { databasePath } from "@/client/paths";
import { matchesName } from "@/client/table-list";
import { EmptyState } from "@/ui/molecules/empty-state";
import { RequestError } from "@/ui/organisms/request-error";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";
import { Skeleton } from "@/ui/primitives/skeleton";

const ROW = "flex min-h-11 items-center px-4 desktop:min-h-9";

export function DatabaseList({ connectionId }: { connectionId: string }) {
  const { t } = useTranslation();
  const { data, error, isFetching, refetch } = useListDatabases(connectionId);
  const [filter, setFilter] = useState("");

  if (error) {
    return (
      <RequestError
        error={error}
        title={t("browse.databases.loadFailed")}
        retrying={isFetching}
        onRetry={() => refetch()}
      />
    );
  }

  if (data?.length === 0) {
    return <EmptyState title={t("browse.databases.empty")}>{t("browse.databases.emptyHint")}</EmptyState>;
  }

  const shown = data?.filter(({ name }) => matchesName(name, filter));

  return (
    <div className="flex flex-col gap-3">
      <Input
        type="search"
        aria-label={t("browse.databases.filter")}
        placeholder={t("browse.databases.filter")}
        value={filter}
        onChange={(event) => setFilter(event.target.value)}
      />
      {shown?.length === 0 ? (
        <EmptyState
          title={t("browse.databases.noMatch")}
          action={<Button onClick={() => setFilter("")}>{t("browse.clearFilter")}</Button>}
        >
          {t("browse.noMatchHint")}
        </EmptyState>
      ) : (
        <ul aria-busy={!shown} className="divide-y divide-rule overflow-hidden rounded-lg border border-edge bg-panel">
          {shown
            ? shown.map(({ name }) => (
                <li key={name}>
                  <Link
                    to={databasePath(connectionId, name)}
                    className={`${ROW} font-mono wrap-anywhere text-link -outline-offset-2! hover:bg-raise`}
                  >
                    {name}
                  </Link>
                </li>
              ))
            : Array.from({ length: 6 }, (_, index) => (
                <li key={index} className={ROW}>
                  <Skeleton className="w-40" />
                </li>
              ))}
        </ul>
      )}
    </div>
  );
}
