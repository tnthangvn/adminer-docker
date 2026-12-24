import type { KeyboardEventHandler } from "react";
import { useTranslation } from "react-i18next";
import type { ColumnKind } from "@/client/api/generated/model";
import { DateInput } from "@/ui/molecules/date-input";
import { DecimalInput } from "@/ui/primitives/decimal-input";
import { Input } from "@/ui/primitives/input";
import { Select } from "@/ui/primitives/select";
import { Textarea } from "@/ui/primitives/textarea";

type ValueInputProps = {
  id?: string;
  kind: ColumnKind;
  enumValues?: string[] | null;
  value: string | null;
  emptyLabel?: string;
  autoFocus?: boolean;
  "aria-label"?: string;
  "aria-invalid"?: true;
  "aria-describedby"?: string;
  onValueChange: (value: string) => void;
  onNull?: () => void;
  onKeyDown?: KeyboardEventHandler;
};

const NULL_OPTION = "null";
const optionOf = (value: string) => `=${value}`;

export function ValueInput({
  kind,
  enumValues,
  value,
  emptyLabel = "",
  onValueChange,
  onNull,
  ...props
}: ValueInputProps) {
  const { t } = useTranslation();
  if (kind === "boolean" || kind === "enum") {
    const known = kind === "boolean" ? ["true", "false"] : (enumValues ?? []);
    const values = value && !known.includes(value) ? [value, ...known] : known;
    const isNull = value === null && onNull !== undefined && emptyLabel === "NULL";
    const isChosen = value !== null && values.includes(value);
    const current = isChosen ? optionOf(value) : isNull ? NULL_OPTION : "";

    return (
      <Select
        className="font-mono"
        value={current}
        onChange={({ target }) => {
          if (target.value === NULL_OPTION) onNull?.();
          else if (target.value) onValueChange(target.value.slice(1));
        }}
        {...props}
      >
        {current === "" && <option value="">{emptyLabel}</option>}
        {values.map((option) => (
          <option key={option} value={optionOf(option)}>
            {option || t("data.emptyText")}
          </option>
        ))}
        {onNull && <option value={NULL_OPTION}>NULL</option>}
      </Select>
    );
  }

  const text = { value: value ?? "", placeholder: emptyLabel, ...props };
  if (kind === "number") return <DecimalInput onValueChange={onValueChange} {...text} />;
  if (kind === "date" || kind === "time" || kind === "timestamp") {
    return <DateInput kind={kind} onValueChange={onValueChange} {...text} />;
  }
  if (kind === "uuid") return <Input onChange={(event) => onValueChange(event.target.value)} {...text} />;
  return <Textarea onChange={(event) => onValueChange(event.target.value)} {...text} />;
}
