import { useTranslation } from "react-i18next";
import type { RedisKeyType } from "@/client/api/redis";
import { hasMixedLineBreaks, keepLineBreaks } from "@/client/line-breaks";
import { hasFields, hasScores, type EntryDraft } from "@/client/redis/entry-draft";
import { Field } from "@/ui/molecules/field";
import { DecimalInput } from "@/ui/primitives/decimal-input";
import { Input } from "@/ui/primitives/input";
import { Textarea } from "@/ui/primitives/textarea";

type EntryFieldsProps = {
  type: RedisKeyType;
  draft: EntryDraft;
  original?: string;
  itemError?: string;
  scoreError?: string;
  isFieldFixed?: boolean;
  autoFocus?: boolean;
  onChange: (draft: EntryDraft) => void;
};

export function EntryFields(props: EntryFieldsProps) {
  const { type, draft, original, itemError, scoreError, isFieldFixed, autoFocus, onChange } = props;
  const { t } = useTranslation();
  const showsField = hasFields(type) && !isFieldFixed;

  return (
    <>
      {showsField && (
        <Field label={t("redis.entry.field")} error={itemError}>
          {(control) => (
            <Input
              {...control}
              name="field"
              autoFocus={autoFocus}
              value={draft.field}
              onChange={(event) => onChange({ ...draft, field: event.target.value })}
            />
          )}
        </Field>
      )}
      <Field label={t("redis.entry.value")} error={showsField ? undefined : itemError}>
        {(control) => (
          <Textarea
            {...control}
            name="value"
            autoFocus={autoFocus && !showsField}
            value={draft.value}
            onChange={(event) => onChange({ ...draft, value: keepLineBreaks(original, event.target.value) })}
          />
        )}
      </Field>
      {original !== undefined && draft.value !== original && hasMixedLineBreaks(original) && (
        <p role="status" className="text-xs text-amber">
          {t("app.mixedLineBreaks")}
        </p>
      )}
      {hasScores(type) && (
        <Field label={t("redis.entry.score")} error={scoreError}>
          {(control) => (
            <DecimalInput
              {...control}
              name="score"
              aria-required
              value={draft.score}
              onValueChange={(score) => onChange({ ...draft, score })}
            />
          )}
        </Field>
      )}
    </>
  );
}
