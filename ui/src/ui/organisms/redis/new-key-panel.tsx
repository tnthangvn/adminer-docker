import { useState } from "react";
import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import { useSetRedisKey, type RedisKeyType, type RedisText } from "@/client/api/redis";
import type { RedisAddress } from "@/client/hooks/use-redis-keys";
import { useUnsavedChanges } from "@/client/hooks/use-unsaved-changes";
import { EDITABLE_TYPES, EMPTY_ENTRY, isSameEntry, newEntry, problemOfEntry, utf8 } from "@/client/redis/entry-draft";
import { EMPTY_EXPIRY, readExpiry } from "@/client/redis/expiry";
import { useErrorText } from "@/client/hooks/use-error-text";
import { Field } from "@/ui/molecules/field";
import { EntryFields } from "@/ui/organisms/redis/entry-fields";
import { ExpiryFields } from "@/ui/organisms/redis/expiry-fields";
import { PanelForm } from "@/ui/organisms/redis/panel-form";
import { SidePanel } from "@/ui/organisms/table-data/side-panel";
import { Input } from "@/ui/primitives/input";
import { Select } from "@/ui/primitives/select";

type NewKeyPanelProps = { address: RedisAddress; onCreated: (key: RedisText) => void; onClose: () => void };

export function NewKeyPanel({ address, onCreated, onClose }: NewKeyPanelProps) {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const { setDirty } = useUnsavedChanges();
  const [name, setName] = useState("");
  const [type, setType] = useState<RedisKeyType>("string");
  const [entry, setEntry] = useState(EMPTY_ENTRY);
  const [expiry, setExpiry] = useState(EMPTY_EXPIRY);
  const [isChecked, setIsChecked] = useState(false);
  const { mutate, reset, isPending, error } = useSetRedisKey({
    mutation: {
      onSuccess: (_, { data: { key } }) => {
        setDirty(false);
        onCreated(key);
      },
    },
  });

  const isTaken = error !== null && errorCodeOf(error) === "KEY.EXISTS";
  const ttl = expiry.amount === "" ? { ttlMs: null } : readExpiry(expiry);
  const entryProblem = problemOfEntry(type, entry);

  const submit = () => {
    setIsChecked(true);
    if (name === "") return "name";
    if (entryProblem) return "score";
    if ("problem" in ttl) return "expiry";
    mutate({
      ...address,
      data: { key: utf8(name), type, entries: [newEntry(type, entry)], ttlMs: ttl.ttlMs, mode: "create" },
    });
  };
  const nameError = isTaken ? errorText(error) : isChecked && name === "" ? t("redis.rename.required") : undefined;

  return (
    <SidePanel title={t("redis.new.title")} isWide onClose={onClose}>
      <div className="min-h-0 flex-1 overflow-auto">
        <PanelForm
          label={t("redis.new.title")}
          action={t("redis.new.create")}
          isDirty={name !== "" || expiry.amount !== "" || !isSameEntry(entry, EMPTY_ENTRY)}
          isPending={isPending}
          error={isTaken ? null : error}
          refusedField={isTaken ? "name" : undefined}
          onSubmit={submit}
          onCancel={onClose}
        >
          <Field label={t("redis.new.name")} error={nameError}>
            {(control) => (
              <Input
                {...control}
                name="name"
                aria-required
                value={name}
                onChange={(event) => {
                  setName(event.target.value);
                  if (isTaken) reset();
                }}
              />
            )}
          </Field>
          <Field label={t("redis.new.type")}>
            {(control) => (
              <Select
                {...control}
                value={type}
                onChange={({ target }) => setType(EDITABLE_TYPES.find((option) => option === target.value) ?? type)}
              >
                {EDITABLE_TYPES.map((option) => (
                  <option key={option} value={option}>
                    {t(`redis.type.${option}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <EntryFields
            type={type}
            draft={entry}
            scoreError={isChecked && entryProblem ? t("redis.entry.scoreInvalid") : undefined}
            onChange={setEntry}
          />
          <ExpiryFields
            label={t("redis.expiry.optional")}
            draft={expiry}
            problem={isChecked && "problem" in ttl ? ttl.problem : undefined}
            onChange={setExpiry}
          />
        </PanelForm>
      </div>
    </SidePanel>
  );
}
