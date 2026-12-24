import { useId, type ReactNode } from "react";
import { cn } from "@/ui/utils";

type ControlProps = { id: string; "aria-invalid"?: true; "aria-describedby"?: string };
type FieldProps = {
  label: string;
  labelClassName?: string;
  error?: ReactNode;
  children: (control: ControlProps) => ReactNode;
};

export function Field({ label, labelClassName, error, children }: FieldProps) {
  const id = useId();
  const errorId = `${id}-error`;

  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <label htmlFor={id} className={cn("text-xs text-muted", labelClassName)}>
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
