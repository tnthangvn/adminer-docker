import type { UseQueryResult } from "@tanstack/react-query";
import { ArrowLeft, ChevronDown, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import type { ApiError } from "@/client/api/request";
import { useErrorText } from "@/client/hooks/use-error-text";
import { PickList } from "@/ui/molecules/pick-list";
import { Button } from "@/ui/primitives/button";
import { Popover } from "@/ui/primitives/popover";
import { cn } from "@/ui/utils";

const PINNED =
  "flex h-11 w-full items-center gap-2 rounded-[4px] px-2.5 text-left text-sm text-link -outline-offset-2! hover:bg-raise tablet:h-10 tablet:text-[13px] desktop:h-7 desktop:text-xs";

type LocationMenuProps = {
  current: string;
  label: string;
  findLabel: string;
  noMatch: string;
  query: UseQueryResult<{ name: string }[], ApiError>;
  pathOf: (name: string) => string;
  pinned?: { label: string; path: string };
  create?: { label: string; path: string; state: unknown };
  open: boolean;
  onOpenChange: (open: boolean) => void;
};

export function LocationMenu(props: LocationMenuProps) {
  const { current, label, findLabel, noMatch, query, pathOf, pinned, create, open, onOpenChange } = props;
  const { t } = useTranslation();
  const errorText = useErrorText();
  const navigate = useNavigate();
  const { data, error, isFetching, refetch } = query;
  const goTo = (path: string, state?: unknown) => {
    onOpenChange(false);
    void navigate(path, { state });
  };
  const pinnedEntry = pinned && (
    <div className="shrink-0 border-b border-edge p-1">
      <button type="button" onClick={() => goTo(pinned.path)} className={PINNED}>
        <ArrowLeft aria-hidden className="size-3.5 shrink-0" />
        <span className="truncate">{pinned.label}</span>
      </button>
      {create && (
        <button type="button" onClick={() => goTo(create.path, create.state)} className={PINNED}>
          <Plus aria-hidden className="size-3.5 shrink-0" />
          <span className="truncate">{create.label}</span>
        </button>
      )}
    </div>
  );

  return (
    <Popover
      label={label}
      open={open}
      onOpenChange={onOpenChange}
      className="w-[420px]"
      trigger={
        <button
          type="button"
          aria-label={label}
          title={current}
          className={cn(
            "flex h-11 min-w-0 items-center gap-1 rounded-[5px] text-fg hover:text-here desktop:h-[30px]",
            !pinned && "desktop:shrink-0",
          )}
        >
          <span className={cn("truncate", pinned ? "desktop:max-w-[24vw]" : "desktop:max-w-[12vw]")}>{current}</span>
          <ChevronDown aria-hidden className="size-3 shrink-0 text-muted" />
        </button>
      }
    >
      {data && !error ? (
        <PickList
          label={findLabel}
          noMatch={noMatch}
          items={data.map(({ name }) => ({ value: name, label: name, text: name }))}
          pinned={pinnedEntry}
          current={current}
          isTall
          onPick={(name) => goTo(pathOf(name))}
        />
      ) : (
        <>
          {pinnedEntry}
          {error ? (
            <div role="alert" className="flex flex-col items-start gap-2 p-3 text-xs">
              <p className="wrap-anywhere">{errorText(error)}</p>
              <Button disabled={isFetching} onClick={() => refetch()}>
                {t("app.retry")}
              </Button>
            </div>
          ) : (
            <p role="status" className="p-3 text-xs text-muted">
              {t("app.loading")}
            </p>
          )}
        </>
      )}
    </Popover>
  );
}
