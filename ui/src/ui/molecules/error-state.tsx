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
};

export function ErrorState({ title, children, detail, retrying, onRetry }: ErrorStateProps) {
  const { t } = useTranslation();

  return (
    <div role="alert">
      <EmptyState
        title={title}
        action={
          onRetry && (
            <Button disabled={retrying} onClick={onRetry}>
              {t("app.retry")}
            </Button>
          )
        }
      >
        {children}
        <ErrorDetail>{detail}</ErrorDetail>
      </EmptyState>
    </div>
  );
}
