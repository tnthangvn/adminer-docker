import { FileUp } from "lucide-react";
import { type DragEvent, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { formatBytes } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { cn } from "@/ui/utils";

type FileDropProps = {
  label: string;
  about: string;
  file: File | null;
  accept?: string;
  disabled: boolean;
  className?: string;
  problemOf: (file: File) => string | null;
  onFile: (file: File | null) => void;
};

export function FileDrop({ label, about, file, accept, disabled, className, problemOf, onFile }: FileDropProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const id = useId();
  const [isOver, setIsOver] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const take = (files: FileList | null) => {
    const [first] = files ?? [];
    if (!first) return;
    const found = files!.length > 1 ? t("transfer.import.single") : problemOf(first);
    setProblem(found);
    onFile(found === null ? first : null);
  };
  const drag = (event: DragEvent, over: boolean) => {
    event.preventDefault();
    event.dataTransfer.dropEffect = disabled ? "none" : "copy";
    setIsOver(over && !disabled);
  };

  return (
    <div className="flex flex-col gap-1.5">
      <label
        htmlFor={id}
        data-over={isOver || undefined}
        onDragEnter={(event) => drag(event, true)}
        onDragOver={(event) => drag(event, true)}
        onDragLeave={(event) => drag(event, event.currentTarget.contains(event.relatedTarget as Node | null))}
        onDrop={(event) => {
          event.preventDefault();
          setIsOver(false);
          if (!disabled) take(event.dataTransfer.files);
        }}
        className={cn(
          "flex min-h-36 flex-col items-center justify-center gap-1.5 rounded-[7px] border border-dashed border-wire bg-panel px-4 py-6 text-center has-focus-visible:outline-2 has-focus-visible:outline-offset-1 has-focus-visible:outline-amber data-over:border-amber data-over:bg-sel",
          disabled ? "opacity-60" : "cursor-pointer hover:border-amber",
          className,
        )}
      >
        <FileUp aria-hidden className="size-6 text-muted" />
        <input
          id={id}
          type="file"
          accept={accept}
          disabled={disabled}
          aria-label={label}
          aria-invalid={problem ? true : undefined}
          aria-describedby={`${id}-about`}
          onChange={(event) => {
            take(event.target.files);
            event.target.value = "";
          }}
          className="sr-only"
        />
        {file ? (
          <>
            <span className="font-mono text-sm wrap-anywhere">{file.name}</span>
            <span className="text-xs text-muted">{formatBytes(file.size, locale)}</span>
            <span className="text-link">{t("transfer.import.change")}</span>
          </>
        ) : (
          <span>
            {t("transfer.import.drop")} <span className="text-link">{t("transfer.import.choose")}</span>
          </span>
        )}
        <span id={`${id}-about`} className="text-xs text-muted">
          {about}
        </span>
      </label>
      {problem && (
        <p role="alert" className="text-xs wrap-anywhere text-bin">
          {problem}
        </p>
      )}
    </div>
  );
}
