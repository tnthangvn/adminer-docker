import { useTranslation } from "react-i18next";
import { EXPIRY_UNITS, type ExpiryDraft, type ExpiryProblem, type ExpiryUnit } from "@/client/redis/expiry";
import { Field } from "@/ui/molecules/field";
import { IntegerInput } from "@/ui/primitives/integer-input";
import { Select } from "@/ui/primitives/select";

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
            <Select
              aria-label={t("redis.expiry.unit")}
              value={draft.unit}
              onChange={({ target }) => {
                const unit = UNITS.find((name) => name === target.value);
                if (unit) onChange({ ...draft, unit });
              }}
            >
              {UNITS.map((unit) => (
                <option key={unit} value={unit}>
                  {t(`redis.expiry.units.${unit}`)}
                </option>
              ))}
            </Select>
          </div>
        </div>
      )}
    </Field>
  );
}
