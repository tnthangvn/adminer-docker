import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { RedisEntry, RedisKeyType, RedisText } from "@/client/api/redis";
import { canEdit, canRemove, isSameItem } from "@/client/redis/entry-draft";
import { BinaryTag } from "@/ui/organisms/redis/key-name";
import { Button } from "@/ui/primitives/button";

const SHORT_NAME = 32;

type EntryListProps = {
  type: RedisKeyType;
  entries: RedisEntry[];
  edited?: RedisEntry;
  editor: ReactNode;
  onEdit: (entry: RedisEntry) => void;
  onRemove: (entry: RedisEntry) => void;
};

export function EntryList({ type, entries, edited, editor, onEdit, onRemove }: EntryListProps) {
  const { t } = useTranslation();
  const editedIndex = edited ? entries.findIndex((entry) => isSameItem(type, entry, edited)) : undefined;
  const editorRow = (
    <li key="editor" className="border-t border-rule pt-2 pb-1.5 first:border-t-0 hover:bg-raise">
      {editor}
    </li>
  );

  const nameOf = ({ field, id, value }: RedisEntry) => {
    if (type === "stream") return id ?? "";
    if (type === "list") return t("redis.entry.index", { index: field?.text });
    return (field ?? value).text.slice(0, SHORT_NAME) || t("redis.entry.empty");
  };

  const rows = entries.map((entry, index) => {
    if (index === editedIndex) return editorRow;
    const { id, field, value, score } = entry;
    const isMessageStart = type !== "stream" || entries[index - 1]?.id !== id;
    const label = type === "stream" ? id : type === "list" ? field?.text : type === "zset" ? score : undefined;
    const name = nameOf(entry);

    return (
      <li
        key={index}
        className={
          isMessageStart
            ? "border-t border-rule px-4 pt-2 pb-1.5 first:border-t-0 hover:bg-raise"
            : "px-4 pb-1.5 hover:bg-raise"
        }
      >
        {isMessageStart && (
          <div className="flex min-h-7 items-center gap-2">
            <span
              className={
                type === "zset"
                  ? "min-w-0 truncate font-mono text-xs text-num"
                  : "min-w-0 truncate font-mono text-[11px] text-muted max-tablet:text-xs"
              }
            >
              {label ?? (type === "hash" && field && <Text text={field} />)}
            </span>
            <span className="ml-auto flex shrink-0 gap-1.5">
              {canEdit(type, entry) && (
                <Button
                  variant="link"
                  aria-label={t("redis.entry.editNamed", { name })}
                  onClick={() => onEdit(entry)}
                  className="tablet:h-9 desktop:h-6"
                >
                  {t("redis.entry.edit")}
                </Button>
              )}
              {canRemove(type, entry) && (
                <Button
                  variant="link"
                  aria-label={t("redis.entry.removeNamed", { name })}
                  onClick={() => onRemove(entry)}
                  className="text-bin tablet:h-9 desktop:h-6"
                >
                  {t("redis.entry.remove")}
                </Button>
              )}
            </span>
          </div>
        )}
        {type === "stream" && field && (
          <p className="font-mono text-[11px] text-muted max-tablet:text-xs">
            <Text text={field} />
          </p>
        )}
        <Value entry={entry} value={value} />
      </li>
    );
  });

  return <ul className="flex flex-col">{editedIndex === -1 ? [editorRow, ...rows] : rows}</ul>;
}

function Text({ text }: { text: RedisText }) {
  const { t } = useTranslation();
  return (
    <>
      {text.text || t("redis.entry.empty")} {text.encoding === "base64" && <BinaryTag />}
    </>
  );
}

function Value({ entry, value }: { entry: RedisEntry; value: RedisText }) {
  const { t } = useTranslation();
  const isBinary = value.encoding === "base64";

  return (
    <div className="font-mono text-xs wrap-anywhere whitespace-pre-wrap max-tablet:text-[15px]">
      {value.text === "" ? (
        <span className="font-sans text-muted">{t("redis.entry.empty")}</span>
      ) : (
        <span className={isBinary ? "text-bin" : "text-str"}>
          {value.text}
          {entry.truncated && "…"}
        </span>
      )}
      {(isBinary || entry.truncated) && (
        <p className="mt-1 font-sans text-xs whitespace-normal text-muted">
          {[isBinary && t("redis.entry.binary"), entry.truncated && t("redis.entry.cut")].filter(Boolean).join(" ")}
        </p>
      )}
    </div>
  );
}
