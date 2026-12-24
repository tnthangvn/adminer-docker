import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useExpireRedisKey, type RedisKey } from "@/client/api/redis";
import type { RedisAddress } from "@/client/hooks/use-redis-keys";
import { EMPTY_EXPIRY, readExpiry } from "@/client/redis/expiry";
import { ExpiryFields } from "@/ui/organisms/redis/expiry-fields";
import { PanelForm } from "@/ui/organisms/redis/panel-form";
import { Button } from "@/ui/primitives/button";

type ExpiryFormProps = { address: RedisAddress; item: RedisKey; onSaved: () => void; onCancel: () => void };

export function ExpiryForm({ address, item, onSaved, onCancel }: ExpiryFormProps) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState(EMPTY_EXPIRY);
  const [isChecked, setIsChecked] = useState(false);
  const { mutate, isPending, error } = useExpireRedisKey({ mutation: { onSuccess: onSaved } });
  const expiry = readExpiry(draft);
  const save = (ttlMs: number | null) => mutate({ ...address, data: { key: item.key, ttlMs } });

  const submit = () => {
    setIsChecked(true);
    if ("problem" in expiry) return "expiry";
    save(expiry.ttlMs);
  };

  return (
    <PanelForm
      label={t("redis.key.expiry")}
      action={t("redis.entry.save")}
      isDirty={draft.amount !== ""}
      isPending={isPending}
      error={error}
      onSubmit={submit}
      onCancel={onCancel}
      extra={
        item.ttlMs != null && (
          <Button variant="link" className="ml-auto" disabled={isPending} onClick={() => save(null)}>
            {t("redis.expiry.never")}
          </Button>
        )
      }
    >
      <ExpiryFields
        label={t("redis.expiry.label")}
        draft={draft}
        problem={isChecked && "problem" in expiry ? expiry.problem : undefined}
        autoFocus
        onChange={setDraft}
      />
    </PanelForm>
  );
}
