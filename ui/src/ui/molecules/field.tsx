import { useId, type ReactNode } from "react";

type ControlProps = { id: string; "aria-invalid"?: true; "aria-describedby"?: string };
type FieldProps = { label: string; error?: ReactNode; children: (control: ControlProps) => ReactNode };

export function Field({ label, error, children }: FieldProps) {
  const id = useId();
  const errorId = `${id}-error`;

  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <label htmlFor={id} className="text-xs text-muted">
        {label}
      </label>
      {children(error ? { id, "aria-invalid": true, "aria-describedby": errorId } : { id })}
      {error && (
        <div id={errorId} role="alert" className="text-xs text-bin">
          {error}
        </div>
      )}
    </div>
  );
}
