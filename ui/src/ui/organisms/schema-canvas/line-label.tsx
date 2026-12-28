import { useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { linkLabel } from "@/client/schema-layout/relations";
import type { WireFocus } from "@/ui/organisms/schema-canvas/wire-focus";
import { lineColour } from "@/ui/organisms/schema-canvas/wires";

const MOST_NAMES = 6;

type LineLabelProps = { focus: WireFocus; colours: ReadonlyMap<string, number> };

export function LineLabel({ focus, colours }: LineLabelProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const links = useSyncExternalStore(focus.subscribe, focus.namedLinks);
  const rest = links.length - MOST_NAMES;
  const count = (value: number) => ({ count: value, value: formatNumber(value, locale) });

  return (
    <div
      ref={(label) => focus.attachLabel(label)}
      aria-hidden
      data-line-label
      hidden={links.length === 0}
      className="schema-panel pointer-events-none absolute top-0 left-0 z-10 w-max max-w-[min(520px,80%)] px-2.5 py-1.5 text-xs"
    >
      {links.length > 1 && <p className="mb-1 text-muted">{t("schema.relation.together", count(links.length))}</p>}
      {links.slice(0, MOST_NAMES).map((link) => (
        <p key={link.id} className="flex items-center gap-2 font-mono">
          <LineSwatch colour={colours.get(link.id) ?? 0} />
          <span className="min-w-0 wrap-anywhere">{linkLabel(link)}</span>
        </p>
      ))}
      {rest > 0 && <p className="text-muted">{t("schema.relation.more", count(rest))}</p>}
    </div>
  );
}

export function LineSwatch({ colour }: { colour: number }) {
  return <span aria-hidden className="schema-swatch" style={lineColour(colour)} />;
}
