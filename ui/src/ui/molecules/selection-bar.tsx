import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/ui/primitives/button";

type SelectionBarProps = {
  label?: string;
  problem?: ReactNode;
  status?: ReactNode;
  actions?: ReactNode;
  dangerousActions: ReactNode;
  onClear: () => void;
};

export function SelectionBar({ label, problem, status, actions, dangerousActions, onClear }: SelectionBarProps) {
  const { t } = useTranslation();
  return (
    <>
      {problem && (
        <div role="alert" className="max-h-40 overflow-auto px-4 pt-2.5 text-bin tablet:px-5">
          {problem}
        </div>
      )}
      <div className="flex min-h-[50px] items-center gap-2 px-4 py-2 max-tablet:overflow-x-auto max-tablet:[scrollbar-width:none] tablet:px-5">
        {label && (
          <>
            <span className="mr-2 shrink-0 font-medium text-here">{label}</span>
            {actions}
            <Button variant="link" className="shrink-0" onClick={onClear}>
              {t("browse.actions.clear")}
            </Button>
          </>
        )}
        <span role="status" className="shrink-0 text-ok">
          {status}
        </span>
        {label && <div className="ml-auto flex shrink-0 gap-2">{dangerousActions}</div>}
      </div>
    </>
  );
}
