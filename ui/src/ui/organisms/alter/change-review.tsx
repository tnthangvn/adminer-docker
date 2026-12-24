import { useState } from "react";
import { useTranslation } from "react-i18next";
import { appliedStatements } from "@/client/alter/applied-statements";
import type { Losses } from "@/client/alter/losses";
import type { ApiError } from "@/client/api/request";
import { useErrorText } from "@/client/hooks/use-error-text";
import type { Review } from "@/client/hooks/use-table-change";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";
import { EmptyState } from "@/ui/molecules/empty-state";
import { ErrorDetail } from "@/ui/molecules/error-detail";
import { SqlBlock } from "@/ui/organisms/structure/sql-block";
import { Button } from "@/ui/primitives/button";

type ChangeReviewProps = {
  review: Review;
  table: string;
  losses: Losses;
  canUndo: boolean;
  error: ApiError | null;
  isPending: boolean;
  onApply: () => void;
  onBack: () => void;
};

export function ChangeReview(props: ChangeReviewProps) {
  const { review, table, losses, canUndo, error, isPending, onApply, onBack } = props;
  const { t } = useTranslation();
  const [isAsking, setIsAsking] = useState(false);
  const { statements, destructive } = review;
  const hasChanges = statements.length > 0;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-auto px-4 py-4 tablet:px-5">
        {hasChanges ? (
          <>
            {destructive && <LossList losses={losses} />}
            {!canUndo && statements.length > 1 && <p className="text-muted">{t("alter.noUndo")}</p>}
            <SqlBlock title={t("alter.reviewTitle", { count: statements.length })} sql={statements.join("\n")} />
          </>
        ) : (
          <EmptyState title={t("alter.noChange")}>{t("alter.noChangeHint")}</EmptyState>
        )}
      </div>
      <div className="flex shrink-0 flex-col gap-2 border-t border-edge bg-panel px-4 py-2.5 tablet:px-5">
        {error && !isAsking && (
          <div role="alert" className="max-h-40 overflow-auto text-xs text-bin">
            <ApplyError error={error} />
          </div>
        )}
        <div className="flex gap-2.5">
          {hasChanges && (
            <Button
              variant={destructive ? "danger" : "primary"}
              disabled={isPending}
              onClick={() => (destructive ? setIsAsking(true) : onApply())}
            >
              {t(isPending ? "alter.applying" : "alter.apply")}
            </Button>
          )}
          <Button disabled={isPending} onClick={onBack}>
            {t("alter.back")}
          </Button>
        </div>
      </div>
      {isAsking && (
        <ConfirmDialog
          title={t("alter.confirmTitle")}
          description={t("alter.confirmText")}
          action={t("alter.confirmAction")}
          cancel={t("alter.cancel")}
          isDangerous
          isPending={isPending}
          error={error && <ApplyError error={error} />}
          typed={{ label: t("alter.confirmType", { name: table }), expected: table }}
          onConfirm={onApply}
          onCancel={() => setIsAsking(false)}
        >
          <div className="max-h-[40vh] overflow-auto">
            <LossList losses={losses} />
          </div>
        </ConfirmDialog>
      )}
    </div>
  );
}

function ApplyError({ error }: { error: ApiError }) {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const message = error.info?.error?.message;
  const progress = appliedStatements(message);
  return (
    <>
      {errorText(error)}
      {progress && <span className="mt-1 block">{t("alter.appliedBefore", progress)}</span>}
      <ErrorDetail>{progress ? progress.message : message}</ErrorDetail>
    </>
  );
}

function LossList({ losses }: { losses: Losses }) {
  const { t } = useTranslation();
  const groups = [
    { title: t("alter.lostColumns"), names: losses.columns },
    { title: t("alter.lostTypes"), names: losses.types.map((change) => t("alter.typeChange", change)) },
    { title: t("alter.lostIndexes"), names: losses.indexes },
    { title: t("alter.lostForeignKeys"), names: losses.foreignKeys },
    { title: t("alter.lostChecks"), names: losses.checks },
  ].filter(({ names }) => names.length > 0);

  return (
    <section aria-label={t("alter.lost")} className="rounded-[7px] border border-bin px-4 py-3 text-xs">
      <h2 className="mb-2 text-[13px] font-semibold text-bin">{t("alter.lost")}</h2>
      <dl className="flex flex-col gap-2">
        {groups.map(({ title, names }) => (
          <div key={title}>
            <dt className="text-muted">{title}</dt>
            {names.map((name) => (
              <dd key={name} className="font-mono wrap-anywhere">
                {name}
              </dd>
            ))}
          </div>
        ))}
      </dl>
    </section>
  );
}
