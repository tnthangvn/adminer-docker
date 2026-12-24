import { useEffect, useRef, type ReactNode, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import type { ApiError } from "@/client/api/request";
import { useUnsavedChanges } from "@/client/hooks/use-unsaved-changes";
import { leavesPanel } from "@/client/redis/key-view";
import { RedisError } from "@/ui/organisms/redis/redis-error";
import { Button } from "@/ui/primitives/button";

type PanelFormProps = {
  label: string;
  action: string;
  isDirty: boolean;
  isPending: boolean;
  isBlocked?: boolean;
  error?: ApiError | null;
  refusedField?: string;
  onSubmit: () => string | undefined;
  onCancel: () => void;
  extra?: ReactNode;
  children: ReactNode;
};

export function PanelForm(props: PanelFormProps) {
  const { label, action, isDirty, isPending, isBlocked = false, error, refusedField } = props;
  const { onSubmit, onCancel, extra, children } = props;
  const { t } = useTranslation();
  const { setDirty } = useUnsavedChanges();
  const form = useRef<HTMLFormElement>(null);

  useEffect(() => setDirty(isDirty, leavesPanel));
  useEffect(() => {
    if (refusedField) form.current?.querySelector<HTMLElement>(`[name="${refusedField}"]`)?.focus();
  }, [refusedField]);

  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    if (isPending || isBlocked) return;
    const wrongField = onSubmit();
    if (wrongField) form.current?.querySelector<HTMLElement>(`[name="${wrongField}"]`)?.focus();
  };

  return (
    <form
      ref={form}
      noValidate
      aria-label={label}
      onSubmit={submit}
      onKeyDown={(event) => {
        if (event.key === "Escape") event.preventDefault();
      }}
      className="flex flex-col gap-3.5 px-4 py-3"
    >
      {children}
      {error && <RedisError error={error} />}
      <div className="flex flex-wrap items-center gap-2.5">
        <Button type="submit" variant="primary" disabled={isPending || isBlocked}>
          {isPending ? t("redis.entry.saving") : action}
        </Button>
        <Button disabled={isPending} onClick={onCancel}>
          {t("redis.entry.cancel")}
        </Button>
        {extra}
      </div>
    </form>
  );
}
