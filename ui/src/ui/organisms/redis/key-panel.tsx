import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import {
  useUpdateRedisEntries,
  type RedisEntry,
  type RedisKey,
  type RedisKeyType,
  type RedisText,
} from "@/client/api/redis";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { useRedisKey } from "@/client/hooks/use-redis-key";
import { useUnsavedChanges } from "@/client/hooks/use-unsaved-changes";
import { useRedisKeyCache, type RedisAddress } from "@/client/hooks/use-redis-keys";
import { isSameItem } from "@/client/redis/entry-draft";
import { idOf } from "@/client/redis/redis-text";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";
import { EmptyState } from "@/ui/molecules/empty-state";
import { DeleteKeys } from "@/ui/organisms/redis/delete-keys";
import { EntryForm } from "@/ui/organisms/redis/entry-form";
import { EntryList } from "@/ui/organisms/redis/entry-list";
import { ExpiryForm } from "@/ui/organisms/redis/expiry-form";
import { Expiry, Size } from "@/ui/organisms/redis/key-list";
import { BinaryTag } from "@/ui/organisms/redis/key-name";
import { RedisError } from "@/ui/organisms/redis/redis-error";
import { RenameForm } from "@/ui/organisms/redis/rename-form";
import { RequestError } from "@/ui/organisms/request-error";
import { SidePanel } from "@/ui/organisms/table-data/side-panel";
import { Button } from "@/ui/primitives/button";
import { Skeleton } from "@/ui/primitives/skeleton";

type Task =
  | { kind: "rename" | "expiry" | "add" | "delete" }
  | { kind: "remove"; entry: RedisEntry }
  | { kind: "edit"; entry: RedisEntry; item: RedisKey };

type KeyPanelProps = {
  address: RedisAddress;
  name: RedisText;
  onRenamed: (to: RedisText) => void;
  onDeleted: (count: number) => void;
  onClose: () => void;
};

export function KeyPanel({ address, name, onRenamed, onDeleted, onClose }: KeyPanelProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const cache = useRedisKeyCache(address);
  const { guard } = useUnsavedChanges();
  const [task, setTask] = useState<Task>();
  const [isSaved, setIsSaved] = useState(false);
  const content = useRedisKey(address, name);
  const { data, error, isFetching, isFetchingNextPage, isFetchNextPageError, hasNextPage, fetchNextPage, refetch } =
    content;
  const item = data?.key;
  const isGone = error !== null && errorCodeOf(error) === "KEY.NOT_FOUND";

  useEffect(() => {
    if (item) cache.update(item);
  }, [cache, item]);
  useEffect(() => {
    if (isGone) cache.forget(new Set([idOf(name)]));
  }, [cache, isGone, name]);

  const start = (next: Task) =>
    guard(() => {
      setIsSaved(false);
      setTask(next);
    });
  const stop = () => guard(() => setTask(undefined));
  const saved = () => {
    setTask(undefined);
    setIsSaved(true);
    void refetch();
  };
  const readLatest = async (type: RedisKeyType, entry: RedisEntry) => {
    const { data: latest, isError } = await refetch();
    if (isError || !latest) return undefined;
    return latest.entries.find((other) => isSameItem(type, other, entry)) ?? null;
  };
  const remove = useUpdateRedisEntries({ mutation: { onSuccess: saved } });
  const isBusy = task !== undefined && data !== undefined;

  const renderBody = () => {
    if (isGone && !isBusy) {
      return (
        <div className="p-4">
          <EmptyState title={t("redis.key.gone")} action={<Button onClick={onClose}>{t("redis.key.close")}</Button>}>
            {t("redis.key.goneHint")}
          </EmptyState>
        </div>
      );
    }
    if (error && !isFetchNextPageError && !isBusy) {
      return (
        <div className="p-4">
          <RequestError
            error={error}
            title={t("redis.key.loadFailed")}
            retrying={isFetching}
            onRetry={() => refetch()}
          />
        </div>
      );
    }
    if (!data || !item) {
      return (
        <div role="status" aria-label={t("app.loading")} className="flex flex-col gap-5 p-4">
          {[0, 1, 2, 3].map((row) => (
            <Skeleton key={row} className="w-full" />
          ))}
        </div>
      );
    }

    const { type } = item;
    const { entries, length } = data;
    const number = (value: number) => formatNumber(value, locale);
    const unit = type === "string" ? "bytes" : type === "stream" ? "messages" : "items";
    const shown = type === "stream" ? new Set(entries.map(({ id }) => id)).size : entries.length;
    const edit = task?.kind === "edit" ? task : undefined;
    const removed = task?.kind === "remove" ? task.entry : undefined;
    const facts = [
      { label: t("redis.keys.typeColumn"), value: t(`redis.type.${type}`) },
      { label: t("redis.keys.expires"), value: <Expiry item={item} /> },
      { label: t("redis.keys.size"), value: <Size bytes={item.bytes} /> },
      ...(type === "other"
        ? []
        : [{ label: t("redis.key.length"), value: t(`redis.key.${unit}`, { count: length, value: number(length) }) }]),
    ];

    return (
      <>
        <dl className="grid grid-cols-2 gap-x-4 gap-y-2 px-4 py-3">
          {facts.map(({ label, value }) => (
            <div key={label}>
              <dt className="text-[11px] text-muted max-tablet:text-xs">{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
        <div className="flex flex-wrap items-center gap-2 border-b border-edge px-4 pb-3">
          <Button onClick={() => start({ kind: "rename" })}>{t("redis.key.rename")}</Button>
          <Button onClick={() => start({ kind: "expiry" })}>{t("redis.key.expiry")}</Button>
          <Button className="text-bin" onClick={() => start({ kind: "delete" })}>
            {t("redis.delete.ask")}
          </Button>
          <span role="status" className="text-xs text-ok">
            {isSaved && t("redis.key.saved")}
          </span>
        </div>
        {task?.kind === "rename" && (
          <div className="border-b border-edge">
            <RenameForm address={address} name={name} onRenamed={onRenamed} onCancel={stop} />
          </div>
        )}
        {task?.kind === "expiry" && (
          <div className="border-b border-edge">
            <ExpiryForm address={address} item={item} onSaved={saved} onCancel={stop} />
          </div>
        )}
        {type === "other" && !edit ? (
          <div className="p-4">
            <EmptyState title={t("redis.key.unreadable")}>{t("redis.key.unreadableHint")}</EmptyState>
          </div>
        ) : (
          <EntryList
            type={type}
            entries={entries}
            edited={edit?.entry}
            editor={
              edit && (
                <EntryForm
                  key={idOf(edit.entry.field ?? edit.entry.value)}
                  address={address}
                  item={edit.item}
                  entry={edit.entry}
                  onReadLatest={() => readLatest(edit.item.type, edit.entry)}
                  onDiscard={() => setTask(undefined)}
                  onSaved={saved}
                  onCancel={stop}
                />
              )
            }
            onEdit={(entry) => start({ kind: "edit", entry, item })}
            onRemove={(entry) => {
              remove.reset();
              start({ kind: "remove", entry });
            }}
          />
        )}
        {error && (
          <div className="px-4 py-2">
            <RedisError error={error} />
          </div>
        )}
        {type !== "string" && type !== "other" && (
          <div className="flex flex-wrap items-center gap-3 border-t border-edge px-4 py-3">
            {hasNextPage && (
              <>
                <span className="text-xs text-muted">
                  {t("redis.key.shown", { shown: number(shown), total: number(length) })}
                </span>
                <Button disabled={isFetching} onClick={() => fetchNextPage()}>
                  {t(isFetchingNextPage ? "app.loading" : "redis.keys.loadMore")}
                </Button>
              </>
            )}
            {task?.kind !== "add" && <Button onClick={() => start({ kind: "add" })}>{t("redis.entry.add")}</Button>}
          </div>
        )}
        {task?.kind === "add" && (
          <div className="border-t border-edge">
            <EntryForm address={address} item={item} onSaved={saved} onCancel={stop} />
          </div>
        )}
        {task?.kind === "delete" && (
          <DeleteKeys address={address} keys={[name]} onDeleted={onDeleted} onCancel={stop} />
        )}
        {removed && (
          <ConfirmDialog
            title={t("redis.entry.removeTitle")}
            description={t(length === 1 ? "redis.entry.removeLast" : "redis.entry.removeText")}
            action={t("redis.entry.remove")}
            cancel={t("redis.entry.cancel")}
            isDangerous
            isPending={remove.isPending}
            error={remove.error && <RedisError error={remove.error} />}
            onConfirm={() => remove.mutate({ ...address, data: { key: name, put: [], remove: [removed] } })}
            onCancel={stop}
          >
            <p className="max-h-28 overflow-auto font-mono text-xs wrap-anywhere text-muted">
              {type === "hash" ? removed.field?.text : type === "stream" ? removed.id : removed.value.text}
            </p>
          </ConfirmDialog>
        )}
      </>
    );
  };

  return (
    <SidePanel title={name.text || t("redis.keys.unnamed")} isWide onClose={onClose}>
      <div className="min-h-0 flex-1 overflow-auto">
        {name.encoding === "base64" && (
          <p className="flex items-center gap-2 px-4 pt-3 text-xs text-muted">
            <BinaryTag /> {t("redis.keys.binaryHint")}
          </p>
        )}
        {renderBody()}
      </div>
    </SidePanel>
  );
}
