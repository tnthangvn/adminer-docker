import { ArrowDown, ArrowUp, X } from "lucide-react";
import { useEffect, useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/ui/primitives/button";
import { cn } from "@/ui/utils";

type SidePanelProps = {
  title: string;
  isWide?: boolean;
  onPrevious?: () => void;
  onNext?: () => void;
  onClose: () => void;
  children: ReactNode;
};

export function SidePanel({ title, isWide, onPrevious, onNext, onClose, children }: SidePanelProps) {
  const { t } = useTranslation();
  const heading = useRef<HTMLHeadingElement>(null);
  const hasSteps = onPrevious !== undefined || onNext !== undefined;

  useEffect(() => heading.current?.focus(), []);

  return (
    <aside
      aria-label={title}
      onKeyDown={(event) => {
        if (event.key === "Escape" && !event.defaultPrevented) onClose();
      }}
      className={cn(
        "flex min-h-0 flex-col border-edge bg-panel max-tablet:fixed max-tablet:inset-0 max-tablet:z-10 tablet:w-[340px] tablet:shrink-0 tablet:border-l",
        isWide && "desktop:w-[520px]",
      )}
    >
      <div className="flex shrink-0 items-center gap-2 border-b border-edge py-1 pr-2 pl-4 tablet:py-2.5 tablet:pr-4">
        <h2
          ref={heading}
          tabIndex={-1}
          className="min-w-0 flex-1 truncate text-[15px] font-semibold outline-none tablet:text-[13px]"
        >
          {title}
        </h2>
        {hasSteps && (
          <>
            <Button aria-label={t("data.previousRow")} disabled={!onPrevious} onClick={onPrevious}>
              <ArrowUp aria-hidden className="size-3.5" />
            </Button>
            <Button aria-label={t("data.nextRow")} disabled={!onNext} onClick={onNext}>
              <ArrowDown aria-hidden className="size-3.5" />
            </Button>
          </>
        )}
        <Button aria-label={t("data.close")} onClick={onClose}>
          <X aria-hidden className="size-3.5" />
        </Button>
      </div>
      {children}
    </aside>
  );
}
