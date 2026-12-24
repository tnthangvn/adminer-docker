import { type ComponentType, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { ErrorState } from "@/ui/molecules/error-state";
import type { CodeAreaProps } from "@/ui/organisms/sql-editor/types";
import { Skeleton } from "@/ui/primitives/skeleton";

type SqlEditorProps = Omit<CodeAreaProps, "label" | "hint" | "suggestionsLabel">;

export function SqlEditor(props: SqlEditorProps) {
  const { t } = useTranslation();
  const [attempt, setAttempt] = useState(0);
  const [failedAttempt, setFailedAttempt] = useState(-1);
  const [loaded, setLoaded] = useState<{ CodeArea: ComponentType<CodeAreaProps> } | null>(null);

  useEffect(() => {
    let current = true;
    import("@/ui/organisms/sql-editor/code-area").then(
      ({ CodeArea }) => current && setLoaded({ CodeArea }),
      () => current && setFailedAttempt(attempt),
    );
    return () => {
      current = false;
    };
  }, [attempt]);

  if (loaded) {
    return (
      <loaded.CodeArea
        {...props}
        label={t("query.editor")}
        hint={t("query.placeholder")}
        suggestionsLabel={t("query.suggestions")}
      />
    );
  }
  if (failedAttempt === attempt) {
    return (
      <div className="p-4">
        <ErrorState title={t("query.loadFailed")} onRetry={() => setAttempt(attempt + 1)}>
          {t("query.loadFailedHint")}
        </ErrorState>
      </div>
    );
  }
  return (
    <div role="status" aria-label={t("app.loading")} className="flex flex-col gap-3 p-4">
      <Skeleton className="w-2/3" />
      <Skeleton className="w-1/2" />
      <Skeleton className="w-1/3" />
    </div>
  );
}
