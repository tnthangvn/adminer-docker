import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { EmptyState } from "@/ui/molecules/empty-state";
import { ErrorDetail } from "@/ui/molecules/error-detail";
import { Button } from "@/ui/primitives/button";

type ErrorStateProps = {
  title: string;
  children: ReactNode;
  detail?: string | null;
  retrying?: boolean;
  onRetry?: () => void;
  link?: ReactNode;
};

export function ErrorState({ title, children, detail, retrying, onRetry, link }: ErrorStateProps) {
  const { t } = useTranslation();

  return (
    <div role="alert">
      <EmptyState
        title={title}
        action={
          (onRetry || link) && (
            <div className="flex flex-wrap items-center gap-4">
              {onRetry && (
                <Button disabled={retrying} onClick={onRetry}>
                  {t("app.retry")}
                </Button>
              )}
              {link}
            </div>
          )
        }
      >
        {children}
        <ErrorDetail>{detail}</ErrorDetail>
      </EmptyState>
    </div>
  );
}
