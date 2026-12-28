import {
  type CSSProperties,
  type MouseEvent,
  type RefObject,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { useTranslation } from "react-i18next";
import { formatNumber } from "@/client/format";
import { type Device, useDevice } from "@/client/hooks/use-device";
import { useLocale } from "@/client/hooks/use-locale";
import type { SchemaLink, SchemaModel } from "@/client/schema-layout/model";
import { layoutNeighbours, MIDDLE, POINTS_HERE } from "@/client/schema-layout/neighbours";
import { shownColumns } from "@/client/schema-layout/place";
import { ZoomTools } from "@/ui/organisms/schema-canvas/canvas-tools";
import { LineLabel } from "@/ui/organisms/schema-canvas/line-label";
import { RelationPopover } from "@/ui/organisms/schema-canvas/relation-popover";
import { moveWithKeys } from "@/ui/organisms/schema-canvas/stage-keys";
import { type CardDetail, TableCard } from "@/ui/organisms/schema-canvas/table-card";
import { useWirePointer } from "@/ui/organisms/schema-canvas/use-wire-pointer";
import { NAMES_FROM, ROWS_FROM, Viewport } from "@/ui/organisms/schema-canvas/viewport";
import { lightUp, WireFocus } from "@/ui/organisms/schema-canvas/wire-focus";
import { LitWires, Wires } from "@/ui/organisms/schema-canvas/wires";

const ASPECT: Record<Device, number> = { phone: 1.1, tablet: 1.7, desktop: 1.5 };
const SMALLEST_FIT: Record<Device, number> = { phone: 0.26, tablet: 0.3, desktop: 0.3 };
const COLUMNS_ZOOM = 0.8;

export type RelationsHandle = {
  ask: (link: SchemaLink, at: Element) => void;
  point: (link: SchemaLink | null) => void;
};

type RelationsDiagramProps = {
  ref: RefObject<RelationsHandle | null>;
  model: SchemaModel;
  schema: string;
  name: string;
  colours: ReadonlyMap<string, number>;
  tintOf: (table: string) => CSSProperties;
  onPick: (table: string) => void;
  onGo: (table: string) => void;
};

export function RelationsDiagram({ ref, model, schema, name, colours, tintOf, onPick, onGo }: RelationsDiagramProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const device = useDevice();
  const [viewport] = useState(() => new Viewport());
  const [focus] = useState(() => new WireFocus());
  const [allColumns, setAllColumns] = useState(false);
  const stage = useRef<HTMLDivElement>(null);
  const view = useSyncExternalStore(viewport.subscribe, viewport.snapshot);
  const around = useMemo(
    () => layoutNeighbours(model, name, { allColumns, aspect: ASPECT[device] }),
    [model, name, allColumns, device],
  );
  const { layout } = around;

  const lines = useWirePointer({
    viewport,
    focus,
    wires: layout.wires,
    lightLinks: (links) => {
      const ids = new Set(links.map(({ id }) => id));
      const wires = layout.wires.filter(({ link }) => ids.has(link.id));
      return lightUp(wires, colours, { dimming: "all", flowing: true });
    },
  });
  useLayoutEffect(() => {
    focus.rest(lightUp(layout.wires, colours, { dimming: "nothing" }));
  }, [focus, layout, colours]);
  useEffect(() => {
    ref.current = {
      ask: (link, at) => lines.ask([link], { at, anchor: () => at.getBoundingClientRect() }),
      point: (link) => !focus.isPinned && focus.hover(link && lines.light([link])),
    };
  });

  useEffect(() => viewport.attach(stage.current!), [viewport]);
  useEffect(() => {
    viewport.setContent(layout.width, layout.height, () => ({
      top: device === "phone" ? 16 : 52,
      right: 16,
      bottom: device === "phone" ? 60 : 16,
      left: 16,
    }));
    const middle = layout.cards.get(name)!;
    const zoom = viewport.fitZoom();
    if (allColumns) viewport.centreWithin(middle, Math.max(zoom, COLUMNS_ZOOM));
    else if (zoom < SMALLEST_FIT[device]) viewport.centreWithin(middle, SMALLEST_FIT[device]);
    else viewport.fit(false);
  }, [viewport, layout, name, allColumns, device]);

  const onClick = (event: MouseEvent) => {
    if (viewport.dragged || event.detail > 1 || lines.click(event)) return;
    const table = (event.target as Element).closest<HTMLElement>("[data-table]")?.dataset.table;
    if (table !== undefined && table !== name) onPick(table);
  };

  const far = view.k < ROWS_FROM;
  const detail: CardDetail = view.k < NAMES_FROM ? "block" : far ? "name" : "rows";
  const middleColumns = model.tables.get(name)!;
  const hasMore = shownColumns(middleColumns, false).length < middleColumns.columns.length;

  return (
    <div className="relative min-h-0 min-w-0 flex-1 bg-ink max-desktop:flex-none max-desktop:basis-[46%]">
      <div
        ref={stage}
        role="group"
        tabIndex={0}
        aria-label={t("schema.relations.canvas", { table: name })}
        aria-describedby="relations-canvas-help"
        className="schema-stage absolute inset-0 overflow-hidden -outline-offset-2"
        onClick={onClick}
        onKeyDown={(event) => moveWithKeys(event, viewport)}
        {...lines.handlers}
      >
        <p id="relations-canvas-help" className="sr-only">
          {t("schema.relations.canvasHelp")}
        </p>
        <div aria-hidden data-world className="schema-world">
          {layout.groups
            .filter((group) => group.key !== MIDDLE)
            .map(({ key, count, x, y, width, height }) => (
              <div
                key={key}
                className="schema-group"
                style={{ "--hue": 0, "--chroma": 0, left: x, top: y, width, height } as CSSProperties}
              >
                <div className="schema-group-name" data-still>
                  {t(key === POINTS_HERE ? "schema.details.referencedBy" : "schema.details.references")}
                  <span>{formatNumber(count, locale)}</span>
                </div>
              </div>
            ))}
          <svg
            width={layout.width}
            height={layout.height}
            className="pointer-events-none absolute top-0 left-0 overflow-visible"
          >
            <Wires wires={layout.wires} colours={colours} far={far} />
            <LitWires focus={focus} colours={colours} far={far} />
          </svg>
          {[...layout.cards.values()].map((card) => {
            const table = around.model.tables.get(card.name)!;
            const isMiddle = card.name === name;
            const hidden = table.columns.length - shownColumns(table, allColumns && isMiddle).length;
            return (
              <TableCard
                key={card.name}
                table={table}
                schema={schema}
                card={card}
                allColumns={allColumns && isMiddle}
                detail={detail}
                emphasis={isMiddle ? "selected" : undefined}
                tint={tintOf(card.name)}
                more={
                  hidden > 0 ? t("schema.moreColumns", { count: hidden, value: formatNumber(hidden, locale) }) : null
                }
                focus={focus}
              />
            );
          })}
        </div>
      </div>
      <div className="pointer-events-none absolute top-3 right-3 left-3 flex items-center gap-2 max-tablet:top-auto max-tablet:bottom-2">
        {hasMore && (
          <button
            type="button"
            aria-pressed={allColumns}
            onClick={() => setAllColumns(!allColumns)}
            className="schema-panel pointer-events-auto h-11 px-3 text-xs text-muted hover:text-fg aria-pressed:text-here desktop:h-9"
          >
            {t(allColumns ? "schema.relations.fewerColumns" : "schema.relations.everyColumn")}
          </button>
        )}
        <ZoomTools
          percent={device === "phone" ? undefined : `${Math.round(view.k * 100)}%`}
          onZoom={(factor) => viewport.zoomBy(factor)}
          onShowAll={() => viewport.fit()}
          className="ml-auto"
        />
      </div>
      <LineLabel focus={focus} colours={colours} />
      {lines.asked && (
        <RelationPopover
          key={lines.asked.id}
          asked={lines.asked}
          model={model}
          colours={colours}
          stage={stage}
          middle={name}
          onShow={lines.show}
          onGo={onGo}
          onRelations={(table) => {
            lines.close();
            onPick(table);
          }}
          onClose={lines.close}
        />
      )}
    </div>
  );
}
