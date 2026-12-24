import { useState } from "react";
import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import { useRenameRedisKey, type RedisText } from "@/client/api/redis";
import type { RedisAddress } from "@/client/hooks/use-redis-keys";
import { useUnsavedChanges } from "@/client/hooks/use-unsaved-changes";
import { utf8 } from "@/client/redis/entry-draft";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";
import { Field } from "@/ui/molecules/field";
import { PanelForm } from "@/ui/organisms/redis/panel-form";
import { Input } from "@/ui/primitives/input";

type RenameFormProps = {
  address: RedisAddress;
  name: RedisText;
  onRenamed: (to: RedisText) => void;
  onCancel: () => void;
};

export function RenameForm({ address, name, onRenamed, onCancel }: RenameFormProps) {
  const { t } = useTranslation();
  const { setDirty } = useUnsavedChanges();
  const isBinary = name.encoding === "base64";
  const initial = isBinary ? "" : name.text;
  const [text, setText] = useState(initial);
  const [isChecked, setIsChecked] = useState(false);
  const { mutate, reset, isPending, error } = useRenameRedisKey({
    mutation: {
      onSuccess: (_, { data: { to } }) => {
        setDirty(false);
        onRenamed(to);
      },
    },
  });
  const isTaken = error !== null && errorCodeOf(error) === "KEY.EXISTS";
  const rename = (overwrite: boolean) => mutate({ ...address, data: { key: name, to: utf8(text), overwrite } });

  const submit = () => {
    setIsChecked(true);
    if (text === "") return "name";
    if (!isBinary && text === name.text) onCancel();
    else rename(false);
  };

  return (
    <>
      <PanelForm
        label={t("redis.key.rename")}
        action={t("redis.rename.action")}
        isDirty={text !== initial}
        isPending={isPending}
        error={isTaken ? null : error}
        onSubmit={submit}
        onCancel={onCancel}
      >
        {isBinary && <p className="text-xs text-muted">{t("redis.rename.binary")}</p>}
        <Field
          label={t("redis.rename.label")}
          error={isChecked && text === "" ? t("redis.rename.required") : undefined}
        >
          {(control) => (
            <Input
              {...control}
              name="name"
              aria-required
              autoFocus
              value={text}
              onChange={(event) => setText(event.target.value)}
            />
          )}
        </Field>
      </PanelForm>
      {isTaken && (
        <ConfirmDialog
          title={t("redis.rename.existsTitle", { name: text })}
          description={t("redis.rename.existsText")}
          action={t("redis.rename.replace")}
          cancel={t("redis.entry.cancel")}
          isDangerous
          isPending={isPending}
          onConfirm={() => rename(true)}
          onCancel={reset}
        />
      )}
    </>
  );
}
