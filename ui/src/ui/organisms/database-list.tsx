import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useLocation, useNavigate, useSearchParams } from "react-router";
import { useListDatabases, useListDatabaseSizes } from "@/client/api/generated/browse/browse";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { System } from "@/client/api/generated/model";
import { groupDatabases } from "@/client/database-groups";
import { formatBytes, formatNumber } from "@/client/format";
import { useDevice } from "@/client/hooks/use-device";
import { useLocale } from "@/client/hooks/use-locale";
import { useSelection } from "@/client/hooks/use-selection";
import { databasePath, type DatabasesState, serverSqlPath } from "@/client/paths";
import { recallDatabases } from "@/client/recent-databases";
import { matchesName, nextTableSort, sortTables, type TableSort } from "@/client/table-list";
import { EmptyState } from "@/ui/molecules/empty-state";
import { DatabaseActions } from "@/ui/organisms/database-actions";
import { DatabaseTable } from "@/ui/organisms/database-table";
import { GroupList } from "@/ui/organisms/group-list";
import { CreatedDatabase } from "@/ui/organisms/new-database/created-database";
import { NewDatabase } from "@/ui/organisms/new-database/new-database";
import { RequestError } from "@/ui/organisms/request-error";
import { Button, buttonLook } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";
import { Skeleton } from "@/ui/primitives/skeleton";

const FIRST_SORT: TableSort = { key: "name", descending: false };

export function DatabaseList({ connectionId }: { connectionId: string }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const navigate = useNavigate();
  const isDesktop = useDevice() === "desktop";
  const [searchParams, setSearchParams] = useSearchParams();
  const location = useLocation();
  const [isCreating, setIsCreating] = useState((location.state as DatabasesState)?.createsDatabase === true);
  const createButton = useRef<HTMLButtonElement>(null);
  const [created, setCreated] = useState<string>();
  const [filter, setFilter] = useState("");
  const [sort, setSort] = useState(FIRST_SORT);
  const { data: connection } = useGetConnection(connectionId);
  const { data: databases, error, isFetching, refetch } = useListDatabases(connectionId);
  const isFile = connection?.system === System.sqlite;
  const sizes = useListDatabaseSizes(connectionId, { query: { enabled: connection !== undefined && !isFile } });
  const hasSizes = !isFile && !sizes.isError;

  const sorted = useMemo(() => {
    const bytesOf = new Map(sizes.data?.map(({ name, sizeBytes }) => [name, sizeBytes]));
    const rows = databases?.map(({ name, isProtected }) => ({ name, isProtected, totalBytes: bytesOf.get(name) }));
    return rows && sortTables(rows, hasSizes ? sort : { ...sort, key: "name" });
  }, [databases, sizes.data, hasSizes, sort]);
  const grouping = useMemo(() => databases && groupDatabases(databases.map(({ name }) => name)), [databases]);
  const recent = useMemo(() => {
    const names = new Set(databases?.map(({ name }) => name));
    return connection ? recallDatabases(connection).filter((name) => names.has(name)) : [];
  }, [connection, databases]);

  const isSearching = filter.trim() !== "";
  const isGrouped = grouping !== undefined && grouping.groups.length > 1;
  const pickedGroup = searchParams.get("group");
  const group = isGrouped ? (grouping.groups.find(({ key }) => key === pickedGroup)?.key ?? null) : null;
  const shown = sorted?.filter(
    ({ name }) => matchesName(name, filter) && (group === null || grouping?.groupOf.get(name)?.key === group),
  );
  const isDeletable = (row: { isProtected: boolean }) => !row.isProtected;
  const selection = useSelection(sorted?.filter(isDeletable) ?? [], shown?.filter(isDeletable) ?? []);
  const canDelete = connection?.capabilities?.dropDatabases === true;
  const canCreate = connection?.capabilities?.createDatabases === true;
  const runsSql = connection?.capabilities?.serverSql === true;

  if (error) {
    return (
      <div className="p-4 tablet:p-5">
        <RequestError
          error={error}
          title={t("browse.databases.loadFailed")}
          retrying={isFetching}
          onRetry={() => refetch()}
        />
      </div>
    );
  }

  const pickGroup = (key: string | null) => setSearchParams(key === null ? {} : { group: key });
  const pathOf = (name: string) => databasePath(connectionId, name);
  const closeNew = () => {
    setIsCreating(false);
    if (location.state) void navigate({ search: location.search }, { replace: true, state: null });
    requestAnimationFrame(() => createButton.current?.focus());
  };
  const showNew = (name: string) => {
    setIsCreating(false);
    setCreated(name);
    setFilter("");
    void navigate({ search: "" }, { replace: true, state: null });
  };
  const tools = (canCreate || runsSql) && (
    <div className="flex gap-2 max-tablet:w-full max-tablet:*:flex-1">
      {runsSql && (
        <Link to={serverSqlPath(connectionId)} className={buttonLook()}>
          {t("browse.databases.runSql")}
        </Link>
      )}
      {canCreate && (
        <Button ref={createButton} variant="primary" onClick={() => setIsCreating(true)} className="px-4 desktop:px-4">
          {t("browse.databases.create.ask")}
        </Button>
      )}
    </div>
  );
  const totalBytes = sorted?.reduce((total, row) => total + (row.totalBytes ?? 0), 0) ?? 0;
  const summary = [
    databases &&
      t("browse.databases.count", { count: databases.length, value: formatNumber(databases.length, locale) }),
    hasSizes && sizes.data && databases?.length !== 0 && formatBytes(totalBytes, locale),
  ].filter(Boolean);

  return (
    <div className="flex min-h-0 flex-1 max-desktop:flex-col">
      {isGrouped && (
        <GroupList
          allLabel={t("browse.databases.all")}
          otherLabel={t("browse.databases.other")}
          hint={t("browse.databases.groupsHint")}
          groups={grouping.groups}
          total={databases?.length ?? 0}
          current={group}
          onPick={pickGroup}
        />
      )}
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <div className="flex min-h-[54px] shrink-0 flex-wrap items-center gap-x-4 gap-y-1 px-4 pt-2 max-desktop:pb-3 tablet:px-5 tablet:pt-3">
          <h1 className="text-lg font-semibold">{t("browse.databases.title")}</h1>
          <p className="text-muted">{databases ? summary.join(", ") : <Skeleton className="w-32" />}</p>
          {databases?.length !== 0 && tools && <div className="ml-auto max-tablet:w-full">{tools}</div>}
        </div>
        <div className="shrink-0 px-4 pb-3 tablet:px-5">
          <Input
            type="search"
            autoFocus={isDesktop}
            aria-label={t("browse.databases.filter")}
            placeholder={t("browse.databases.filter")}
            value={filter}
            onChange={(event) => setFilter(event.target.value)}
            onKeyDown={(event) => {
              const match = isSearching && shown?.[0];
              if (event.key === "Enter" && match) void navigate(pathOf(match.name));
            }}
            className="tablet:w-[280px]"
          />
        </div>
        {created !== undefined && (
          <CreatedDatabase key={created} name={created} path={pathOf(created)} onClose={() => setCreated(undefined)} />
        )}
        {recent.length > 0 && !isSearching && <RecentDatabases names={recent} pathOf={pathOf} />}
        <div className="min-h-0 flex-1 overflow-auto border-t border-edge">
          {databases?.length === 0 ? (
            <div className="p-4 tablet:p-5">
              <EmptyState title={t("browse.databases.empty")} action={tools}>
                {t("browse.databases.emptyHint")}
              </EmptyState>
            </div>
          ) : shown?.length === 0 ? (
            <div className="p-4 tablet:p-5">
              <EmptyState
                title={t("browse.databases.noMatch")}
                action={
                  <Button
                    onClick={() => {
                      setFilter("");
                      pickGroup(null);
                    }}
                  >
                    {t("browse.clearFilter")}
                  </Button>
                }
              >
                {t("browse.noMatchHint")}
              </EmptyState>
            </div>
          ) : (
            <DatabaseTable
              rows={shown}
              created={created}
              selection={canDelete ? selection : undefined}
              sort={sort}
              hasSizes={hasSizes}
              isMeasuring={sizes.isPending}
              largestBytes={Math.max(0, ...(sorted ?? []).map((row) => row.totalBytes ?? 0))}
              pathOf={pathOf}
              onSort={(key) => setSort(nextTableSort(sort, key))}
            />
          )}
        </div>
        {connection && canDelete && (
          <DatabaseActions
            connection={connection}
            databases={selection.chosen}
            onDeleted={(names) => {
              selection.drop(names);
              if (created !== undefined && names.includes(created)) setCreated(undefined);
            }}
            onClear={selection.clear}
          />
        )}
        {connection && isCreating && canCreate && (
          <NewDatabase connection={connection} onCreated={showNew} onClose={closeNew} />
        )}
      </div>
    </div>
  );
}

function RecentDatabases({ names, pathOf }: { names: string[]; pathOf: (name: string) => string }) {
  const { t } = useTranslation();
  return (
    <section
      aria-labelledby="recent-databases"
      className="flex shrink-0 items-center gap-3 px-4 pb-3 max-tablet:flex-col max-tablet:items-stretch max-tablet:gap-1.5 tablet:px-5"
    >
      <h2 id="recent-databases" className="shrink-0 text-xs text-muted">
        {t("browse.databases.recent")}
      </h2>
      <ul className="flex min-w-0 gap-2 max-tablet:-mx-4 max-tablet:overflow-x-auto max-tablet:px-4 max-tablet:[scrollbar-width:none]">
        {names.map((name) => (
          <li key={name} className="min-w-0 max-tablet:shrink-0">
            <Link
              to={pathOf(name)}
              title={name}
              className="flex h-11 max-w-[220px] items-center rounded-[5px] border border-edge bg-panel px-3 font-mono text-link hover:border-wire tablet:h-10 desktop:h-[30px] desktop:text-xs"
            >
              <span className="truncate whitespace-pre">{name}</span>
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}
