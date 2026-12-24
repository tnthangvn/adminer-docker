import { useTranslation } from "react-i18next";
import type { RedisText } from "@/client/api/redis";

export function KeyName({ name, label = name.text }: { name: RedisText; label?: string }) {
  const { t } = useTranslation();
  return (
    <>
      <span className="truncate">{label || t("redis.keys.unnamed")}</span>
      {name.encoding === "base64" && <BinaryTag />}
    </>
  );
}

export function BinaryTag() {
  const { t } = useTranslation();
  return (
    <span
      title={t("redis.keys.binaryHint")}
      className="shrink-0 rounded-[4px] border border-edge px-1.5 font-sans text-[11px] text-muted"
    >
      {t("redis.keys.binary")}
    </span>
  );
}
