import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import type { ListedGroup } from "@/client/table-groups";
import { Skeleton } from "@/ui/primitives/skeleton";

const ITEM =
  "flex items-center gap-2 text-muted hover:text-fg aria-pressed:text-here max-desktop:h-11 max-desktop:shrink-0 max-desktop:rounded-full max-desktop:border max-desktop:border-edge max-desktop:px-3.5 max-desktop:aria-pressed:border-amber desktop:h-7 desktop:w-full desktop:px-4 desktop:text-left desktop:text-xs desktop:-outline-offset-2! desktop:hover:bg-raise desktop:aria-pressed:bg-sel";

type GroupListProps = {
  groups?: ListedGroup[];
  total: number;
  current: string | null;
  allLabel: string;
  otherLabel: string;
  hint?: ReactNode;
  onPick: (key: string | null) => void;
};

export function GroupList({ groups, total, current, allLabel, otherLabel, hint, onPick }: GroupListProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const items = groups && [{ key: null, name: allLabel, size: total }, ...groups];

  return (
    <aside
      aria-label={t("browse.groups.title")}
      aria-busy={!items}
      className="flex shrink-0 border-edge bg-panel max-desktop:border-b desktop:w-[264px] desktop:flex-col desktop:border-r"
    >
      <h2 className="px-4 pt-3.5 pb-2 text-xs font-semibold max-desktop:sr-only">{t("browse.groups.title")}</h2>
      <ul className="flex min-h-0 min-w-0 max-desktop:gap-2 max-desktop:overflow-x-auto max-desktop:px-4 max-desktop:py-2 max-desktop:[scrollbar-width:none] desktop:flex-col desktop:overflow-y-auto">
        {items
          ? items.map(({ key, name, size }) => (
              <li key={JSON.stringify(key)} className="max-desktop:shrink-0">
                <button type="button" aria-pressed={key === current} onClick={() => onPick(key)} className={ITEM}>
                  <span className={key ? "truncate font-mono" : "truncate"}>{name ?? otherLabel}</span>{" "}
                  <span className="text-muted desktop:ml-auto">{formatNumber(size, locale)}</span>
                </button>
              </li>
            ))
          : Array.from({ length: 6 }, (_, index) => (
              <li key={index} className="flex h-11 items-center desktop:h-7 desktop:px-4">
                <Skeleton className="w-24" />
              </li>
            ))}
      </ul>
      {hint && <p className="px-4 py-3 text-xs text-muted max-desktop:hidden">{hint}</p>}
    </aside>
  );
}
