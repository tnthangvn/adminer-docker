import { useTranslation } from "react-i18next";

export function Legend() {
  const { t } = useTranslation();
  return (
    <ul
      aria-label={t("schema.legend")}
      className="schema-panel flex flex-wrap items-center gap-x-4 gap-y-1 px-3 py-[7px] text-xs max-tablet:gap-x-3 max-tablet:px-2.5"
    >
      <li className="flex items-center gap-[7px]">
        <svg aria-hidden width="34" height="12" fill="none" className="shrink-0 stroke-fg">
          <path d="M2 6H32M6 1V11M22 6L32 1M22 6L32 11" />
        </svg>
        1-n
      </li>
      <li className="flex items-center gap-[7px]">
        <svg aria-hidden width="34" height="12" fill="none" className="shrink-0 stroke-fg">
          <path d="M2 6H32M6 1V11M28 1V11" />
        </svg>
        1-1
      </li>
      <li className="flex items-center gap-[7px]">
        <svg aria-hidden width="46" height="12" fill="none" className="shrink-0 stroke-link">
          <path d="M2 6H16M30 6H44M6 1V11M40 1V11M8 6L16 1M8 6L16 11M38 6L30 1M38 6L30 11" />
          <rect x="16" y="1" width="14" height="10" strokeDasharray="2 2" />
        </svg>
        <span>
          n-n
          <span className="max-tablet:sr-only"> {t("schema.throughJoinTable")}</span>
        </span>
      </li>
    </ul>
  );
}
