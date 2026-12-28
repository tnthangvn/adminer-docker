import { ChevronLeft } from "lucide-react";
import { type ReactNode, type RefObject, useState } from "react";
import { useTranslation } from "react-i18next";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import type { SchemaLink, SchemaModel } from "@/client/schema-layout/model";
import { describeLink, linkLabel } from "@/client/schema-layout/relations";
import { KindMark } from "@/ui/organisms/schema-canvas/legend";
import { LineSwatch } from "@/ui/organisms/schema-canvas/line-label";
import type { Asked } from "@/ui/organisms/schema-canvas/wire-focus";
import { Button } from "@/ui/primitives/button";
import { Popover } from "@/ui/primitives/popover";

type RelationPopoverProps = {
  asked: Asked;
  model: SchemaModel;
  colours: ReadonlyMap<string, number>;
  stage: RefObject<HTMLElement | null>;
  middle?: string;
  onShow: (links: SchemaLink[]) => void;
  onGo: (table: string) => void;
  onRelations: (table: string) => void;
  onClose: () => void;
};

export function RelationPopover({
  asked,
  model,
  colours,
  stage,
  middle,
  onShow,
  onGo,
  onRelations,
  onClose,
}: RelationPopoverProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const { links } = asked;
  const [chosen, setChosen] = useState<SchemaLink | null>(links.length === 1 ? links[0]! : null);
  const [anchor] = useState(() => ({ getBoundingClientRect: asked.anchor, contextElement: asked.at ?? undefined }));
  const choose = (link: SchemaLink | null) => {
    setChosen(link);
    onShow(link ? [link] : links);
  };

  return (
    <Popover
      open
      label={chosen ? t("schema.relation.title") : t("schema.relation.choose")}
      anchor={anchor}
      updatePositionStrategy="always"
      side={asked.side}
      sideOffset={asked.at ? 6 : 14}
      onOpenChange={(open) => !open && onClose()}
      onInteractOutside={(event) => {
        if (stage.current?.contains(event.target as Node)) event.preventDefault();
      }}
      onOpenAutoFocus={(event) => {
        if (chosen) return;
        event.preventDefault();
        (event.currentTarget as HTMLElement).focus({ preventScroll: true });
      }}
      onCloseAutoFocus={(event) => {
        event.preventDefault();
        if (document.activeElement !== document.body) return;
        const target = asked.at?.isConnected ? (asked.at as HTMLElement) : stage.current;
        target?.focus({ preventScroll: true });
      }}
      className="z-40 w-[380px]"
    >
      {chosen ? (
        <Relation
          key={chosen.id}
          link={chosen}
          model={model}
          colour={colours.get(chosen.id) ?? 0}
          middle={middle}
          onBack={links.length > 1 ? () => choose(null) : null}
          onGo={onGo}
          onRelations={onRelations}
        />
      ) : (
        <>
          <p className="border-b border-edge px-3.5 py-2.5 font-semibold">
            {t("schema.relation.together", { count: links.length, value: formatNumber(links.length, locale) })}
          </p>
          <ul className="overflow-auto py-1" onPointerLeave={() => onShow(links)}>
            {links.map((link) => (
              <li key={link.id}>
                <button
                  type="button"
                  onClick={() => choose(link)}
                  onPointerEnter={() => onShow([link])}
                  onFocus={() => onShow([link])}
                  className="flex min-h-11 w-full items-center gap-2 px-3.5 py-1 text-left font-mono text-xs hover:bg-raise focus-visible:-outline-offset-2 desktop:min-h-7"
                >
                  <LineSwatch colour={colours.get(link.id) ?? 0} />
                  <span className="min-w-0 wrap-anywhere">{linkLabel(link)}</span>
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
    </Popover>
  );
}

type RelationProps = {
  link: SchemaLink;
  model: SchemaModel;
  colour: number;
  middle?: string;
  onBack: (() => void) | null;
  onGo: (table: string) => void;
  onRelations: (table: string) => void;
};

function Relation({ link, model, colour, middle, onBack, onGo, onRelations }: RelationProps) {
  const { t } = useTranslation();
  const { from, to, key } = link;
  const { kind, join, pairs, optional } = describeLink(model, link);
  const tables = [...new Set([from, to, ...(join ? [join.other] : [])])];

  return (
    <>
      <div className="flex items-start gap-2.5 border-b border-edge px-3.5 py-3">
        {onBack && (
          <button
            type="button"
            aria-label={t("schema.relation.back")}
            title={t("schema.relation.back")}
            onClick={onBack}
            className="-my-2 -ml-2 flex size-11 shrink-0 items-center justify-center rounded-[5px] text-muted hover:bg-raise hover:text-fg desktop:my-0 desktop:size-6"
          >
            <ChevronLeft aria-hidden className="size-4" />
          </button>
        )}
        <span className="mt-2">
          <LineSwatch colour={colour} />
        </span>
        <ul className="min-w-0 flex-1 font-mono text-[13px] leading-5">
          {pairs.map((pair) => (
            <li key={pair.from} className="wrap-anywhere">
              {from}.<b className="font-semibold">{pair.from}</b> <span className="text-muted">→</span> {to}.
              <b className="font-semibold">{pair.to}</b>
            </li>
          ))}
        </ul>
      </div>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 px-3.5 py-3 text-xs">
        <Fact name={t("schema.relation.kind")}>
          <span className="flex items-center gap-2 font-semibold">
            <KindMark kind={kind} />
            {kind}, {t(KIND_NAMES[kind])}
          </span>
          <span className="mt-0.5 block text-muted">{t(KIND_HINTS[kind], { from, to })}</span>
          {join && (
            <span className="mt-1.5 block">
              {t(join.first === join.second ? "schema.relation.linksItself" : "schema.relation.links", {
                from,
                first: join.first,
                second: join.second,
              })}
            </span>
          )}
        </Fact>
        <Fact name={t("schema.relation.constraint")}>
          <span className="font-mono">{key.name}</span>
        </Fact>
        <Fact name="ON DELETE">
          <span className="font-mono">{key.onDelete}</span>
        </Fact>
        <Fact name="ON UPDATE">
          <span className="font-mono">{key.onUpdate}</span>
        </Fact>
        <Fact name={t("schema.relation.empty")}>
          {optional.length === 0
            ? t("schema.relation.required")
            : pairs.length > 1
              ? t("schema.relation.optionalColumns", { columns: optional.join(", ") })
              : t("schema.relation.optional")}
        </Fact>
      </dl>
      <div className="flex flex-col gap-2 border-t border-edge px-3.5 py-3">
        {tables.map((table) => (
          <div key={table} className="flex flex-wrap items-center gap-2 max-tablet:[&>button]:flex-1">
            <span className="min-w-0 flex-1 font-mono text-xs wrap-anywhere max-tablet:basis-full">{table}</span>
            <Button aria-label={t("schema.relation.goTo", { table })} onClick={() => onGo(table)}>
              {t("schema.relation.go")}
            </Button>
            {table !== middle && (
              <Button aria-label={t("schema.relations.title", { table })} onClick={() => onRelations(table)}>
                {t("schema.relation.relations")}
              </Button>
            )}
          </div>
        ))}
      </div>
    </>
  );
}

const KIND_NAMES = { "n-1": "schema.relation.manyToOne", "1-1": "schema.relation.oneToOne" } as const;
const KIND_HINTS = { "n-1": "schema.relation.manyToOneHint", "1-1": "schema.relation.oneToOneHint" } as const;

function Fact({ name, children }: { name: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-muted">{name}</dt>
      <dd className="min-w-0 wrap-anywhere">{children}</dd>
    </>
  );
}
