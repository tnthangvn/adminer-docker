type SegmentedProps<Value extends string> = {
  label: string;
  value: Value;
  options: readonly { value: Value; label: string }[];
  onChange: (value: Value) => void;
};

export function Segmented<Value extends string>({ label, value, options, onChange }: SegmentedProps<Value>) {
  return (
    <div role="group" aria-label={label} className="flex gap-0.5 rounded-[7px] border border-edge bg-ink p-[3px]">
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          aria-pressed={option.value === value}
          onClick={() => onChange(option.value)}
          className="h-11 flex-1 rounded-[5px] border border-transparent text-muted hover:text-fg aria-pressed:border-edge aria-pressed:bg-raise aria-pressed:text-fg tablet:h-10 desktop:h-[30px]"
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}
