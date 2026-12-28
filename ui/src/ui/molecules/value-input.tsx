import type { KeyboardEventHandler } from "react";
import { useTranslation } from "react-i18next";
import type { ColumnKind } from "@/client/api/generated/model";
import { DateInput } from "@/ui/molecules/date-input";
import { SearchSelect } from "@/ui/molecules/search-select";
import { DecimalInput } from "@/ui/primitives/decimal-input";
import { Input } from "@/ui/primitives/input";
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
      <SearchSelect
        isMono
        value={current}
        options={[
          ...(current === "" && emptyLabel ? [{ value: "", label: emptyLabel }] : []),
          ...values.map((option) => ({ value: optionOf(option), label: option || t("data.emptyText") })),
          ...(onNull ? [{ value: NULL_OPTION, label: "NULL" }] : []),
        ]}
        onChange={(option) => {
          if (option === NULL_OPTION) onNull?.();
          else onValueChange(option.slice(1));
        }}
        {...props}
      />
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
