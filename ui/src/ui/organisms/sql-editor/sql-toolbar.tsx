import { useId } from "react";
import { useTranslation } from "react-i18next";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { CheckboxField } from "@/ui/molecules/checkbox-field";
import { DEFAULT_ROW_LIMIT, MAX_ROW_LIMIT, readRowLimit } from "@/ui/organisms/sql-editor/row-limit";
import type { SqlTarget } from "@/ui/organisms/sql-editor/types";
import { Button } from "@/ui/primitives/button";
import { IntegerInput } from "@/ui/primitives/integer-input";

export type SqlOptions = { rowLimit: string; stopOnError: boolean; transaction: boolean };
export type SqlActivity = "idle" | "running" | "cancelling";

const MODIFIER = /Mac|iPhone|iPad/.test(navigator.userAgent) ? "⌘" : "Ctrl+";

type SqlToolbarProps = {
  target: SqlTarget;
  options: SqlOptions;
  activity: SqlActivity;
  onOptions: (options: SqlOptions) => void;
  onRun: () => void;
  onRunAll: () => void;
  onExplain: (analyze: boolean) => void;
  onCancel: () => void;
};

export function SqlToolbar({
  target,
  options,
  activity,
  onOptions,
  onRun,
  onRunAll,
  onExplain,
  onCancel,
}: SqlToolbarProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const limitId = useId();
  const limitIsValid = readRowLimit(options.rowLimit) !== null;
  const blocked = activity !== "idle" || target.sql === "";

  return (
    <div className="flex shrink-0 flex-wrap items-center gap-x-3.5 gap-y-2 border-y border-edge bg-panel px-4 py-2.5 text-xs">
      {activity === "idle" ? (
        <Button variant="primary" disabled={blocked || !limitIsValid} onClick={onRun} className="max-tablet:flex-1">
          {t(target.isSelection ? "query.runSelection" : "query.run")}
          <kbd className="font-sans font-normal max-desktop:hidden">{MODIFIER}Enter</kbd>
        </Button>
      ) : (
        <Button disabled={activity === "cancelling"} onClick={onCancel} className="max-tablet:flex-1">
          {t(activity === "cancelling" ? "query.cancelling" : "query.cancel")}
        </Button>
      )}
      {target.statements > 1 && (
        <Button
          disabled={activity !== "idle" || !limitIsValid}
          title={`${MODIFIER}Shift+Enter`}
          onClick={onRunAll}
          className="max-tablet:flex-1"
        >
          {t("query.runAll")}
        </Button>
      )}
      <Button disabled={blocked} onClick={() => onExplain(false)} className="max-tablet:flex-1">
        {t("query.explain")}
      </Button>
      <Button
        disabled={blocked}
        title={t("query.explainAnalyzeHint")}
        onClick={() => onExplain(true)}
        className="max-tablet:flex-1"
      >
        {t("query.explainAnalyze")}
      </Button>
      <div className="flex items-center gap-2">
        <label htmlFor={limitId} className="text-muted">
          {t("query.rowLimit")}
        </label>
        <IntegerInput
          id={limitId}
          maxLength={5}
          value={options.rowLimit}
          aria-invalid={!limitIsValid || undefined}
          aria-describedby={limitIsValid ? undefined : `${limitId}-hint`}
          onValueChange={(rowLimit) => onOptions({ ...options, rowLimit })}
          onBlur={() => options.rowLimit === "" && onOptions({ ...options, rowLimit: String(DEFAULT_ROW_LIMIT) })}
          className="w-20 tablet:w-[72px] desktop:h-[30px] desktop:w-16"
        />
      </div>
      <CheckboxField
        label={t("query.transaction")}
        checked={options.transaction}
        onChange={(transaction) => onOptions({ ...options, transaction })}
      />
      {!options.transaction && (
        <CheckboxField
          label={t("query.stopOnError")}
          checked={options.stopOnError}
          onChange={(stopOnError) => onOptions({ ...options, stopOnError })}
        />
      )}
      {!limitIsValid && (
        <p id={`${limitId}-hint`} role="alert" className="basis-full text-bin">
          {t("query.rowLimitHint", { max: formatNumber(MAX_ROW_LIMIT, locale) })}
        </p>
      )}
      <span role="status" className="sr-only">
        {activity === "running" ? t("query.running") : ""}
      </span>
    </div>
  );
}
