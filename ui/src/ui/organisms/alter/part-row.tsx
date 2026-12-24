import { X } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/ui/primitives/button";
import { cn } from "@/ui/utils";

type PartRowProps = {
  label: string;
  name: string;
  isRemoved: boolean;
  className?: string;
  onRemove: () => void;
  onRestore: () => void;
  children: ReactNode;
};

export function PartRow({ label, name, isRemoved, className, onRemove, onRestore, children }: PartRowProps) {
  const { t } = useTranslation();

  if (isRemoved) {
    return (
      <li aria-label={label} className="flex min-h-11 items-center gap-3 border-b border-rule px-4 py-1.5 tablet:px-5">
        <span className="min-w-0 truncate font-mono text-xs text-muted line-through">{name}</span>
        <span className="shrink-0 text-xs text-bin">{t("alter.willBeRemoved")}</span>
        <Button variant="link" aria-label={t("alter.undoNamed", { name })} onClick={onRestore}>
          {t("alter.undo")}
        </Button>
      </li>
    );
  }

  return (
    <li
      aria-label={label}
      className="relative border-b border-rule px-4 py-3 tablet:px-5 desktop:flex desktop:items-start desktop:gap-2 desktop:py-1.5"
    >
      <div className={cn("grid min-w-0 flex-1 gap-3 desktop:gap-2", className)}>{children}</div>
      <Button
        variant="link"
        aria-label={t("alter.removeNamed", { name: name || t("alter.unnamed") })}
        title={t("alter.remove")}
        onClick={onRemove}
        className="text-muted max-desktop:mt-2 max-desktop:text-bin desktop:size-[34px]"
      >
        <X aria-hidden className="size-3.5" />
        <span className="desktop:sr-only">{t("alter.remove")}</span>
      </Button>
    </li>
  );
}

type PartListProps = {
  title: string;
  hint?: string;
  addLabel: string;
  header?: ReactNode;
  onAdd: () => void;
  children: ReactNode;
};

export function PartList({ title, hint, addLabel, header, onAdd, children }: PartListProps) {
  return (
    <section aria-label={title} className="border-t border-edge">
      <h2 className="px-4 pt-4 pb-2 text-[13px] font-semibold tablet:px-5">{title}</h2>
      {header}
      <ul>{children}</ul>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 px-4 py-3 tablet:px-5">
        <Button onClick={onAdd}>{addLabel}</Button>
        {hint && <p className="text-xs text-muted">{hint}</p>}
      </div>
    </section>
  );
}
