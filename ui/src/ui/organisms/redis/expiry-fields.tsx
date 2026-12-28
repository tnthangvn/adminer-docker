import { useTranslation } from "react-i18next";
import { EXPIRY_UNITS, type ExpiryDraft, type ExpiryProblem, type ExpiryUnit } from "@/client/redis/expiry";
import { Field } from "@/ui/molecules/field";
import { SearchSelect } from "@/ui/molecules/search-select";
import { IntegerInput } from "@/ui/primitives/integer-input";

type ExpiryFieldsProps = {
  label: string;
  draft: ExpiryDraft;
  problem?: ExpiryProblem;
  autoFocus?: boolean;
  onChange: (draft: ExpiryDraft) => void;
};

const UNITS = Object.keys(EXPIRY_UNITS) as ExpiryUnit[];

export function ExpiryFields({ label, draft, problem, autoFocus, onChange }: ExpiryFieldsProps) {
  const { t } = useTranslation();

  return (
    <Field label={label} error={problem && t(`redis.expiry.${problem}`)}>
      {(control) => (
        <div className="flex gap-2">
          <IntegerInput
            {...control}
            name="expiry"
            autoFocus={autoFocus}
            value={draft.amount}
            onValueChange={(amount) => onChange({ ...draft, amount })}
          />
          <div className="w-32 shrink-0">
            <SearchSelect
              aria-label={t("redis.expiry.unit")}
              value={draft.unit}
              options={UNITS.map((unit) => ({ value: unit, label: t(`redis.expiry.units.${unit}`) }))}
              onChange={(unit) => onChange({ ...draft, unit })}
            />
          </div>
        </div>
      )}
    </Field>
  );
}
