import { FileUp } from "lucide-react";
import { type DragEvent, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { formatBytes } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { ACCEPTED_FILES, formatOf } from "@/ui/organisms/import-form/import-file";
import { cn } from "@/ui/utils";

type FileDropProps = { file: File | null; disabled: boolean; onFile: (file: File | null) => void };

export function FileDrop({ file, disabled, onFile }: FileDropProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const id = useId();
  const [isOver, setIsOver] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const take = (files: FileList | null) => {
    const [first] = files ?? [];
    if (!first) return;
    const several = files!.length > 1;
    const usable = !several && formatOf(first.name) !== null;
    setProblem(
      several ? t("transfer.import.single") : usable ? null : t("transfer.import.unsupported", { name: first.name }),
    );
    onFile(usable ? first : null);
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
        )}
      >
        <FileUp aria-hidden className="size-6 text-muted" />
        <input
          id={id}
          type="file"
          accept={ACCEPTED_FILES}
          disabled={disabled}
          aria-label={t("transfer.import.file")}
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
          {t("transfer.import.accepted")}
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
