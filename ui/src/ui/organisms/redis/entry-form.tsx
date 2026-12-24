import { useState } from "react";
import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import { useUpdateRedisEntries, type RedisEntry, type RedisKey } from "@/client/api/redis";
import { useErrorText } from "@/client/hooks/use-error-text";
import type { RedisAddress } from "@/client/hooks/use-redis-keys";
import {
  canEdit,
  changeOfEntry,
  draftOfEntry,
  EMPTY_ENTRY,
  hasFields,
  hasScores,
  isSameEntry,
  newEntry,
  problemOfEntry,
} from "@/client/redis/entry-draft";
import { EntryFields } from "@/ui/organisms/redis/entry-fields";
import { PanelForm } from "@/ui/organisms/redis/panel-form";
import { ChangedValue } from "@/ui/organisms/table-data/changed-value";

type EntryFormProps = {
  address: RedisAddress;
  item: RedisKey;
  onSaved: () => void;
  onCancel: () => void;
} & (
  | { entry?: undefined }
  | {
      entry: RedisEntry;
      onReadLatest: () => Promise<RedisEntry | null | undefined>;
      onDiscard: () => void;
    }
);

export function EntryForm(props: EntryFormProps) {
  const { address, item, entry, onSaved, onCancel } = props;
  const { t } = useTranslation();
  const errorText = useErrorText();
  const [initial] = useState(() => (entry ? draftOfEntry(entry) : EMPTY_ENTRY));
  const [draft, setDraft] = useState(initial);
  const [seen, setSeen] = useState(entry);
  const [latest, setLatest] = useState<RedisEntry | null>();
  const [isChecked, setIsChecked] = useState(false);
  const { mutate, reset, isPending, error } = useUpdateRedisEntries({
    mutation: {
      onSuccess: onSaved,
      onError: async (failure) => {
        if (props.entry && errorCodeOf(failure) === "ROW.CHANGED") setLatest(await props.onReadLatest());
      },
    },
  });
  const { key, type } = item;

  const isTaken = error !== null && errorCodeOf(error) === "KEY.FIELD_EXISTS";
  const problem = problemOfEntry(type, draft);
  const isLost = latest === null || (latest !== undefined && !canEdit(type, latest));

  const save = (original?: RedisEntry) => {
    setIsChecked(true);
    if (problem) return problem;
    setSeen(original);
    setLatest(undefined);
    const change = original
      ? changeOfEntry(type, original, draft)
      : { put: [], add: [newEntry(type, draft)], remove: [] };
    mutate({ ...address, data: { key, ...change } });
  };
  const submit = () => {
    if (!entry || !isSameEntry(draft, initial)) return save(seen);
    onCancel();
  };

  return (
    <PanelForm
      label={t(entry ? "redis.entry.edit" : "redis.entry.add")}
      action={t("redis.entry.save")}
      isDirty={!isSameEntry(draft, initial)}
      isPending={isPending}
      isBlocked={latest !== undefined}
      error={isTaken || latest !== undefined ? null : error}
      refusedField={isTaken ? (hasFields(type) ? "field" : "value") : undefined}
      onSubmit={submit}
      onCancel={onCancel}
    >
      {entry && hasFields(type) && <p className="font-mono text-xs wrap-anywhere">{entry.field?.text}</p>}
      <EntryFields
        type={type}
        draft={draft}
        original={entry && initial.value}
        itemError={isTaken ? errorText(error) : undefined}
        scoreError={isChecked && problem ? t("redis.entry.scoreInvalid") : undefined}
        isFieldFixed={entry !== undefined}
        autoFocus
        onChange={(next) => {
          setDraft(next);
          if (isTaken) reset();
        }}
      />
      {isLost && (
        <p role="alert" className="text-xs text-bin">
          {t("redis.entry.lost")}
        </p>
      )}
      {props.entry && latest && !isLost && (
        <ChangedValue
          latest={hasScores(type) ? latest.score : latest.value.text}
          isPending={isPending}
          onKeepMine={() => save(latest)}
          onTakeLatest={props.onDiscard}
        />
      )}
    </PanelForm>
  );
}
