import { useTranslation } from "react-i18next";
import { lineColour } from "@/ui/organisms/schema-canvas/wires";

const SHAPES = {
  "1-n": { width: 34, path: "M2 6H32M6 1V11M22 6L32 1M22 6L32 11" },
  "n-1": { width: 34, path: "M2 6H32M28 1V11M12 6L2 1M12 6L2 11" },
  "1-1": { width: 34, path: "M2 6H32M6 1V11M28 1V11" },
  "n-n": { width: 46, path: "M2 6H16M30 6H44M6 1V11M40 1V11M8 6L16 1M8 6L16 11M38 6L30 1M38 6L30 11" },
};

export function KindMark({ kind }: { kind: keyof typeof SHAPES }) {
  const { width, path } = SHAPES[kind];
  return (
    <svg aria-hidden width={width} height="12" fill="none" className="shrink-0 stroke-current">
      <path d={path} />
      {kind === "n-n" && <rect x="16" y="1" width="14" height="10" strokeDasharray="2 2" />}
    </svg>
  );
}

export function Legend() {
  const { t } = useTranslation();
  return (
    <ul
      aria-label={t("schema.legend")}
      className="schema-panel flex flex-wrap items-center gap-x-4 gap-y-1 px-3 py-[7px] text-xs max-tablet:gap-x-3 max-tablet:px-2.5"
    >
      <li className="flex items-center gap-[7px]">
        <KindMark kind="1-n" />
        1-n
      </li>
      <li className="flex items-center gap-[7px]">
        <KindMark kind="1-1" />
        1-1
      </li>
      <li className="flex items-center gap-[7px]">
        <KindMark kind="n-n" />
        <span>
          n-n
          <span className="max-tablet:sr-only"> {t("schema.throughJoinTable")}</span>
        </span>
      </li>
      <li className="flex items-center gap-[7px] max-tablet:sr-only">
        <svg aria-hidden width="24" height="12" fill="none" className="shrink-0">
          {[0, 1, 2].map((colour) => (
            <path
              key={colour}
              d={`M1 ${2 + colour * 4}H23`}
              className="schema-swatch-line"
              style={lineColour(colour)}
            />
          ))}
        </svg>
        {t("schema.ownColour")}
      </li>
    </ul>
  );
}
