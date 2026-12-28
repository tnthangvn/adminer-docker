import { useId, useState, type ReactNode, type SubmitEvent } from "react";
import { AlertDialog, AlertDialogCancel } from "@/ui/primitives/alert-dialog";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";

type ConfirmDialogProps = {
  title: string;
  description: string;
  action: string;
  cancel: string;
  isDangerous?: boolean;
  isPending?: boolean;
  isBlocked?: boolean;
  error?: ReactNode;
  typed?: { label: string; expected: string };
  children?: ReactNode;
  onConfirm: () => void;
  onCancel: () => void;
};

export function ConfirmDialog(props: ConfirmDialogProps) {
  const { title, description, action, cancel, isDangerous, isPending, isBlocked, error, typed, children } = props;
  const { onConfirm, onCancel } = props;
  const id = useId();
  const [answer, setAnswer] = useState({ text: "", expected: typed?.expected });
  const text = answer.expected === typed?.expected ? answer.text : "";
  const isReady = !isPending && !isBlocked && (!typed || text === typed.expected);

  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    if (isReady) onConfirm();
  };

  return (
    <AlertDialog title={title} description={description} onCancel={isPending ? undefined : onCancel}>
      <form onSubmit={submit} className="flex flex-col gap-4">
        {children}
        {typed && (
          <div className="flex flex-col gap-1.5">
            <label htmlFor={id} className="text-xs wrap-anywhere text-muted">
              {typed.label}
            </label>
            <Input
              id={id}
              autoFocus
              value={text}
              onChange={(event) => setAnswer({ text: event.target.value, expected: typed.expected })}
            />
          </div>
        )}
        {error && (
          <div role="alert" className="text-xs text-bin">
            {error}
          </div>
        )}
        <div className="flex flex-wrap gap-2.5">
          <Button type="submit" variant={isDangerous ? "danger" : "primary"} disabled={!isReady}>
            {action}
          </Button>
          <AlertDialogCancel asChild>
            <Button disabled={isPending}>{cancel}</Button>
          </AlertDialogCancel>
        </div>
      </form>
    </AlertDialog>
  );
}
