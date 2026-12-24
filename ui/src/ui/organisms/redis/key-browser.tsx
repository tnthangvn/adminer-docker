import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import type { RedisText } from "@/client/api/redis";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { useRedisKeyView } from "@/client/hooks/use-redis-key-view";
import { useRedisKeyCache, useRedisKeys, type RedisAddress } from "@/client/hooks/use-redis-keys";
import { useUnsavedChanges } from "@/client/hooks/use-unsaved-changes";
import { redisDatabasesPath } from "@/client/paths";
import { flatRows, groupedRows } from "@/client/redis/key-rows";
import { idOf } from "@/client/redis/redis-text";
import { readStored, writeStored } from "@/client/storage";
import { EmptyState } from "@/ui/molecules/empty-state";
import { DeleteKeys } from "@/ui/organisms/redis/delete-keys";
import { KeyFilter } from "@/ui/organisms/redis/key-filter";
import { KeyList } from "@/ui/organisms/redis/key-list";
import { KeyPanel } from "@/ui/organisms/redis/key-panel";
import { NewKeyPanel } from "@/ui/organisms/redis/new-key-panel";
import { RequestError } from "@/ui/organisms/request-error";
import { Button } from "@/ui/primitives/button";
import { ToggleText } from "@/ui/primitives/toggle-text";

const GROUPING_KEY = "redisGrouping";
const NOTHING: ReadonlySet<string> = new Set();

function withChanged(ids: ReadonlySet<string>, changed: readonly string[], isIn: boolean): ReadonlySet<string> {
  const next = new Set(ids);
  for (const id of changed) {
    if (isIn) next.add(id);
    else next.delete(id);
  }
  return next;
}

export function KeyBrowser({ address }: { address: RedisAddress }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const { view, searchOf, change } = useRedisKeyView();
  const cache = useRedisKeyCache(address);
  const { setDirty } = useUnsavedChanges();
  const { keys, error, isFetching, isFetchingNextPage, isFetchNextPageError, hasNextPage, fetchNextPage, refetch } =
    useRedisKeys(address, view);
  const [scrollElement, setScrollElement] = useState<HTMLDivElement | null>(null);
  const [isGrouped, setIsGrouped] = useState(() => readStored("localStorage", GROUPING_KEY) !== "off");
  const [open, setOpen] = useState(NOTHING);
  const [selected, setSelected] = useState(NOTHING);
  const [isDeleting, setIsDeleting] = useState(false);
  const [notice, setNotice] = useState("");

  const rows = useMemo(() => keys && (isGrouped ? groupedRows(keys, open) : flatRows(keys)), [keys, isGrouped, open]);
  const allIds = useMemo(() => keys?.map(({ key }) => idOf(key)) ?? [], [keys]);
  const chosen = useMemo(
    () => keys?.filter(({ key }) => selected.has(idOf(key))).map(({ key }) => key) ?? [],
    [keys, selected],
  );
  const isFiltered = view.search !== "" || view.type !== null;
  const amount = (count: number) => ({ count, value: formatNumber(count, locale) });

  const group = () => {
    setIsGrouped(!isGrouped);
    writeStored("localStorage", GROUPING_KEY, isGrouped ? "off" : "on");
  };
  const select = (ids: readonly string[], isSelected: boolean) => {
    setNotice("");
    setSelected(withChanged(selected, ids, isSelected));
  };
  const show = (key: RedisText | undefined) => change({ key, isNew: false });
  const showNew = (key: RedisText) => {
    show(key);
    cache.reload();
  };
  const reportDeleted = (count: number) => {
    setIsDeleting(false);
    setSelected(NOTHING);
    setNotice(t("redis.delete.done", amount(count)));
  };

  const renderList = () => {
    if (error && !isFetchNextPageError) {
      return (
        <div className="p-4 tablet:p-5">
          <RequestError
            error={error}
            title={t("redis.keys.loadFailed")}
            retrying={isFetching}
            onRetry={() => refetch()}
          />
        </div>
      );
    }
    if (keys?.length === 0) {
      const state = hasNextPage ? "notYet" : isFiltered ? "noMatch" : "empty";
      return (
        <div className="p-4 tablet:p-5">
          <EmptyState
            title={t(`redis.keys.${state}`)}
            action={
              hasNextPage ? (
                <Button disabled={isFetching} onClick={() => fetchNextPage()}>
                  {t(isFetchingNextPage ? "app.loading" : "redis.keys.searchOn")}
                </Button>
              ) : (
                isFiltered && (
                  <Button onClick={() => change({ search: "", type: null })}>{t("redis.keys.clear")}</Button>
                )
              )
            }
          >
            {t(`redis.keys.${state}Hint`)}
          </EmptyState>
        </div>
      );
    }
    return (
      <KeyList
        rows={rows}
        allIds={allIds}
        selected={selected}
        activeId={view.key && idOf(view.key)}
        scrollElement={scrollElement}
        hrefOf={(key) => searchOf({ key, isNew: false })}
        onSelect={select}
        onToggle={(prefix) => setOpen(withChanged(open, [prefix], !open.has(prefix)))}
      />
    );
  };

  return (
    <div className="flex min-h-0 flex-1 [font-variant-ligatures:none]">
      <div className="@container flex min-h-0 min-w-0 flex-1 flex-col">
        <div className="flex min-h-[54px] shrink-0 flex-wrap items-center gap-x-4 gap-y-1 px-4 pt-2 max-desktop:pb-3 tablet:px-5 tablet:pt-3">
          <h1 className="text-lg font-semibold">{t("redis.databases.name", { index: address.database })}</h1>
          <Link
            to={redisDatabasesPath(address.connectionId)}
            className="flex h-11 items-center text-xs text-link hover:underline desktop:h-6"
          >
            {t("redis.databases.all")}
          </Link>
          <Button className="ml-auto" onClick={() => !view.isNew && change({ key: undefined, isNew: true })}>
            {t("redis.keys.new")}
          </Button>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1.5 px-4 pb-3 tablet:px-5">
          <KeyFilter
            key={view.search}
            search={view.search}
            type={view.type}
            onSearch={(search) => (search === view.search ? void refetch() : change({ search }))}
            onType={(type) => change({ type })}
          />
          <ToggleText isPressed={isGrouped} onPress={group}>
            {t("redis.keys.group")}
          </ToggleText>
          <Button disabled={isFetching} onClick={cache.refresh}>
            {t("redis.keys.refresh")}
          </Button>
        </div>
        <div ref={setScrollElement} className="min-h-0 flex-1 overflow-auto border-t border-edge">
          {renderList()}
        </div>
        {keys && (keys.length > 0 || notice) && (
          <div className="flex min-h-[50px] shrink-0 items-center gap-2 border-t border-edge bg-panel px-4 py-2 text-xs max-tablet:overflow-x-auto max-tablet:[scrollbar-width:none] tablet:px-5">
            {chosen.length > 0 ? (
              <>
                <span className="mr-2 shrink-0 font-medium text-here">
                  {t("redis.delete.selected", amount(chosen.length))}
                </span>
                <Button variant="link" className="shrink-0" onClick={() => setSelected(NOTHING)}>
                  {t("redis.delete.clear")}
                </Button>
                <Button className="ml-auto shrink-0 text-bin" onClick={() => setIsDeleting(true)}>
                  {t("redis.delete.ask")}
                </Button>
              </>
            ) : (
              <>
                <span className="shrink-0 text-muted">
                  {t(hasNextPage ? "redis.keys.loaded" : "redis.keys.allLoaded", amount(keys.length))}
                </span>
                {hasNextPage && keys.length > 0 && (
                  <Button className="shrink-0" disabled={isFetching} onClick={() => fetchNextPage()}>
                    {t(isFetchingNextPage ? "app.loading" : "redis.keys.loadMore")}
                  </Button>
                )}
                {isFetchNextPageError && (
                  <span role="alert" className="text-bin">
                    {t("redis.keys.moreFailed")}
                  </span>
                )}
                <span role="status" className="shrink-0 text-ok">
                  {notice}
                </span>
              </>
            )}
          </div>
        )}
      </div>
      {view.isNew ? (
        <NewKeyPanel address={address} onCreated={showNew} onClose={() => show(undefined)} />
      ) : (
        view.key && (
          <KeyPanel
            key={idOf(view.key)}
            address={address}
            name={view.key}
            onRenamed={showNew}
            onDeleted={(count) => {
              reportDeleted(count);
              show(undefined);
            }}
            onClose={() => show(undefined)}
          />
        )
      )}
      {isDeleting && (
        <DeleteKeys
          address={address}
          keys={chosen}
          onDeleted={(count) => {
            if (view.key && selected.has(idOf(view.key))) {
              setDirty(false);
              show(undefined);
            }
            reportDeleted(count);
          }}
          onCancel={() => setIsDeleting(false)}
        />
      )}
    </div>
  );
}
