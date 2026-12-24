type CheckboxFieldProps = { label: string; hint?: string; checked: boolean; onChange: (checked: boolean) => void };

export function CheckboxField({ label, hint, checked, onChange }: CheckboxFieldProps) {
  return (
    <label className="flex items-start gap-2 py-1.5 desktop:py-0">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
        className="mt-0.5 size-5 shrink-0 accent-amber desktop:size-3.5"
      />
      <span className="max-desktop:pt-0.5">
        {label}
        {hint && <span className="block text-xs text-muted">{hint}</span>}
      </span>
    </label>
  );
}
