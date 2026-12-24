import { CalendarDays, Clock } from "lucide-react";
import { useRef, type ComponentProps } from "react";
import { useTranslation } from "react-i18next";
import { Input } from "@/ui/primitives/input";
import { cn } from "@/ui/utils";

export type DateKind = "date" | "time" | "timestamp";

const PICKERS = {
  date: { type: "date", readable: /^\d{4}-\d{2}-\d{2}/ },
  time: { type: "time", readable: /^\d{2}:\d{2}(?::\d{2})?/ },
  timestamp: { type: "datetime-local", readable: /^\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}(?::\d{2})?/ },
} as const;

const zoneOf = (text: string) => /\d:\d{2}(?:\.\d+)?([-+][\d:]+|Z)$/i.exec(text)?.[1] ?? "";

type DateInputProps = Omit<ComponentProps<typeof Input>, "type" | "value" | "onChange"> & {
  kind: DateKind;
  value: string;
  onValueChange: (value: string) => void;
};

export function DateInput({ kind, value, onValueChange, className, ...props }: DateInputProps) {
  const { t } = useTranslation();
  const picker = useRef<HTMLInputElement>(null);
  const { type, readable } = PICKERS[kind];
  const Icon = kind === "time" ? Clock : CalendarDays;

  return (
    <span className="relative block">
      <Input
        className={cn("pr-11", className)}
        value={value}
        onChange={(event) => onValueChange(event.target.value)}
        {...props}
      />
      <input
        ref={picker}
        type={type}
        step={kind === "date" ? undefined : 1}
        tabIndex={-1}
        aria-hidden
        value={readable.exec(value)?.[0].replace(" ", "T") ?? ""}
        onChange={(event) => {
          const picked = event.target.value.replace("T", " ");
          if (picked) onValueChange(kind === "date" ? picked : picked + zoneOf(value));
        }}
        className="pointer-events-none absolute inset-y-0 right-0 w-10 opacity-0"
      />
      <button
        type="button"
        aria-label={t(kind === "time" ? "data.pickTime" : "data.pickDate")}
        disabled={props.disabled}
        onClick={() => picker.current?.showPicker()}
        className="absolute inset-y-px right-px flex w-10 items-center justify-center rounded-[5px] text-muted hover:text-fg"
      >
        <Icon aria-hidden className="size-4" />
      </button>
    </span>
  );
}
