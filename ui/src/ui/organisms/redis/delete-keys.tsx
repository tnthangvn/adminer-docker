import { useTranslation } from "react-i18next";
import { useDeleteRedisKeys, type RedisText } from "@/client/api/redis";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { useRedisKeyCache, type RedisAddress } from "@/client/hooks/use-redis-keys";
import { idOf } from "@/client/redis/redis-text";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";
import { RedisError } from "@/ui/organisms/redis/redis-error";

const SHOWN_NAMES = 20;
const SHORT_NAME = 48;

type DeleteKeysProps = {
  address: RedisAddress;
  keys: RedisText[];
  onDeleted: (count: number) => void;
  onCancel: () => void;
};

export function DeleteKeys({ address, keys, onDeleted, onCancel }: DeleteKeysProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const cache = useRedisKeyCache(address);
  const { mutate, isPending, error } = useDeleteRedisKeys({
    mutation: {
      onSuccess: ({ affected }) => {
        cache.forget(new Set(keys.map(idOf)));
        onDeleted(affected);
      },
    },
  });
  const number = (value: number) => formatNumber(value, locale);
  const [first] = keys;
  const name = first && first.text.length > SHORT_NAME ? `${first.text.slice(0, SHORT_NAME)}…` : first?.text;
  const amount = { count: keys.length, value: number(keys.length), name: name || t("redis.keys.unnamed") };
  const hidden = keys.length - SHOWN_NAMES;

  return (
    <ConfirmDialog
      title={t("redis.delete.title", amount)}
      description={t("redis.delete.text", amount)}
      action={t("redis.delete.action", amount)}
      cancel={t("redis.entry.cancel")}
      isDangerous
      isPending={isPending}
      error={error && <RedisError error={error} />}
      onConfirm={() => mutate({ ...address, data: { keys } })}
      onCancel={onCancel}
    >
      <ul className="max-h-40 overflow-auto font-mono text-xs wrap-anywhere text-muted">
        {keys.slice(0, SHOWN_NAMES).map((key) => (
          <li key={idOf(key)}>{key.text || t("redis.keys.unnamed")}</li>
        ))}
        {hidden > 0 && (
          <li className="font-sans">{t("redis.delete.more", { count: hidden, value: number(hidden) })}</li>
        )}
      </ul>
    </ConfirmDialog>
  );
}
