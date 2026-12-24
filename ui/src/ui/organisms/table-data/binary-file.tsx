import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import { getReadFileUrl, useGetFileVersion, writeFile } from "@/client/api/generated/browse/browse";
import type { Affected, FileVersion, RowKey, System } from "@/client/api/generated/model";
import type { ApiError } from "@/client/api/request";
import { formatBytes } from "@/client/format";
import { useDownload } from "@/client/hooks/use-download";
import { useErrorText } from "@/client/hooks/use-error-text";
import { useLocale } from "@/client/hooks/use-locale";
import type { TableAddress } from "@/client/paths";
import { safeFileName } from "@/client/transfer/export-file-name";
import { FileDrop } from "@/ui/organisms/file-drop";
import { TransferProgress } from "@/ui/organisms/export-form/transfer-progress";
import { ChangedValue } from "@/ui/organisms/table-data/changed-value";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { Button } from "@/ui/primitives/button";

const MAX_FILE_BYTES = 64 * 1024 * 1024;

type Pending = { file: File; version: string };

type BinaryFileProps = {
  address: TableAddress;
  system: System;
  columnName: string;
  rowKey: RowKey;
  isNull: boolean;
  canReplace: boolean;
  startsOpen?: boolean;
  onSaved: () => void;
  onDirtyChange: (isDirty: boolean) => void;
};

export function BinaryFile(props: BinaryFileProps) {
  const { address, system, columnName, rowKey, isNull, canReplace, startsOpen = false, onSaved, onDirtyChange } = props;
  const { connectionId, database, schema, table } = address;
  const { t } = useTranslation();
  const { locale } = useLocale();
  const errorText = useErrorText();
  const [isOpen, setIsOpen] = useState(startsOpen);
  const [pending, setPending] = useState<Pending | null>(null);
  const [latest, setLatest] = useState<FileVersion | null>(null);
  const cell = { column: columnName, key: JSON.stringify(rowKey) };
  const current = useGetFileVersion(connectionId, database, schema, table, cell, {
    query: { enabled: isOpen && canReplace, refetchOnWindowFocus: false },
  });
  const download = useDownload();
  const { mutate, isPending, error, reset } = useMutation<Affected, ApiError, Pending>({
    mutationFn: ({ file, version }) =>
      writeFile(connectionId, database, schema, table, file, { ...cell, version }).catch(async (failure: ApiError) => {
        if (errorCodeOf(failure) !== "ROW.CHANGED") throw failure;
        const { data, error: unread } = await current.refetch();
        if (!data) throw unread ?? failure;
        setLatest(data);
        return { affected: 0 };
      }),
    onSuccess: ({ affected }) => {
      if (affected === 0) return;
      drop();
      onSaved();
    },
  });

  const drop = () => {
    setPending(null);
    setLatest(null);
    onDirtyChange(false);
  };
  const choose = (file: File | null) => {
    reset();
    setLatest(null);
    setPending(file && current.data ? { file, version: current.data.version } : null);
    onDirtyChange(file !== null);
  };
  const sizeOf = ({ bytes }: FileVersion) => (typeof bytes === "number" ? formatBytes(bytes, locale) : null);
  const failure = download.error;

  return (
    <div className="flex flex-col gap-2 font-sans text-xs whitespace-normal">
      <div className="flex flex-wrap items-center gap-2">
        {!isNull && (
          <Button
            disabled={download.isPending}
            onClick={() =>
              download.start({
                name: `${safeFileName(`${table}-${columnName}`)}.bin`,
                url: getReadFileUrl(connectionId, database, schema, table, cell),
                init: {},
              })
            }
          >
            {t("data.file.download")}
          </Button>
        )}
        {canReplace && !isOpen && (
          <Button onClick={() => setIsOpen(true)}>{t(isNull ? "data.file.upload" : "data.file.replace")}</Button>
        )}
        {current.data && <span className="text-muted">{sizeOf(current.data)}</span>}
      </div>
      {download.bytes !== undefined && (
        <TransferProgress label={t("data.file.downloading")} bytes={download.bytes} onCancel={download.cancel} />
      )}
      {download.saved && (
        <p role="status" className="wrap-anywhere text-ok">
          {t("transfer.export.done", {
            name: download.saved.name,
            size: formatBytes(download.saved.bytes, locale),
          })}
        </p>
      )}
      {failure && (
        <p role="alert" className="text-bin">
          {failure.reason === "cut"
            ? t("data.file.cut")
            : failure.reason
              ? t("transfer.export.notSaved")
              : errorText(failure)}
        </p>
      )}
      {current.error && <MutationError error={current.error} />}
      {isOpen && canReplace && (
        <>
          <FileDrop
            label={t("data.file.choose")}
            about={t(system === "mysql" ? "data.file.limitOfServer" : "data.file.limit", {
              size: formatBytes(MAX_FILE_BYTES, locale),
            })}
            file={pending?.file ?? null}
            disabled={isPending || !current.data}
            className="min-h-24 py-3"
            problemOf={({ size }) =>
              size > MAX_FILE_BYTES
                ? t("data.file.tooLarge", {
                    size: formatBytes(size, locale),
                    limit: formatBytes(MAX_FILE_BYTES, locale),
                  })
                : null
            }
            onFile={choose}
          />
          {pending && latest && (
            <ChangedValue
              latest={sizeOf(latest)}
              isPending={isPending}
              onKeepMine={() => {
                const next = { file: pending.file, version: latest.version };
                setPending(next);
                setLatest(null);
                mutate(next);
              }}
              onTakeLatest={() => {
                drop();
                onSaved();
              }}
            />
          )}
          {error && <MutationError error={error} />}
          {pending && !latest && (
            <div className="flex gap-2">
              <Button variant="primary" disabled={isPending} onClick={() => mutate(pending)}>
                {t(isPending ? "data.file.saving" : "data.file.save")}
              </Button>
              <Button disabled={isPending} onClick={() => choose(null)}>
                {t("data.cancel")}
              </Button>
            </div>
          )}
        </>
      )}
    </div>
  );
}
