import {
  type CSSProperties,
  type MouseEvent,
  useCallback,
  useDeferredValue,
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
import { colourLinks } from "@/client/schema-layout/colours";
import { groupTables } from "@/client/schema-layout/groups";
import { layoutSchema } from "@/client/schema-layout/layout";
import { buildSchemaModel, type SchemaGraph, type SchemaLink } from "@/client/schema-layout/model";
import { shownColumns } from "@/client/schema-layout/place";
import { readSavedView, writeSavedView } from "@/client/schema-layout/saved-view";
import { matchesName } from "@/client/table-list";
import { EmptyState } from "@/ui/molecules/empty-state";
import { CanvasTools, ZoomTools } from "@/ui/organisms/schema-canvas/canvas-tools";
import { Legend } from "@/ui/organisms/schema-canvas/legend";
import { LineLabel } from "@/ui/organisms/schema-canvas/line-label";
import { Minimap } from "@/ui/organisms/schema-canvas/minimap";
import { RelationPopover } from "@/ui/organisms/schema-canvas/relation-popover";
import { RelationsDialog, type TableView } from "@/ui/organisms/schema-canvas/relations-dialog";
import { moveWithKeys } from "@/ui/organisms/schema-canvas/stage-keys";
import { breakableName, type CardDetail, TableCard } from "@/ui/organisms/schema-canvas/table-card";
import { TableDirectory } from "@/ui/organisms/schema-canvas/table-directory";
import { TableSearch } from "@/ui/organisms/schema-canvas/table-search";
import { useWirePointer } from "@/ui/organisms/schema-canvas/use-wire-pointer";
import { NAMES_FROM, ROWS_FROM, type Settled, Viewport } from "@/ui/organisms/schema-canvas/viewport";
import { type Dimming, lightUp, WireFocus } from "@/ui/organisms/schema-canvas/wire-focus";
import { LitWires, Wires } from "@/ui/organisms/schema-canvas/wires";
import "@/ui/organisms/schema-canvas/schema-canvas.css";

const ASPECT: Record<Device, number> = { phone: 0.65, tablet: 0.8, desktop: 1.9 };
const HUES = [195, 305, 150, 20, 265, 120, 340];
const OVERSCAN = 400;
const LINE_GAP = 5;
const FAR_LINE_GAP = 9;
const USUAL_LAYOUT = { allColumns: false, aspect: ASPECT.desktop };

export type SchemaCanvasProps = {
  graph: SchemaGraph;
  schema: string;
  viewName: string;
  initialTable?: string | null;
  onOpenTable: (table: string, view: TableView) => void;
};

export function SchemaCanvas(props: SchemaCanvasProps) {
  const { t } = useTranslation();
  if (props.graph.tables.length === 0) {
    return (
      <div className="p-4 tablet:p-5">
        <EmptyState title={t("schema.empty")}>{t("schema.emptyHint")}</EmptyState>
      </div>
    );
  }
  return <Diagram {...props} />;
}

function Diagram({ graph, schema, viewName, initialTable = null, onOpenTable }: SchemaCanvasProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const device = useDevice();
  const [viewport] = useState(() => new Viewport());
  const [saved] = useState(() => readSavedView(viewName));
  const view = useSyncExternalStore(viewport.subscribe, viewport.snapshot);
  const toolsRef = useRef<HTMLDivElement>(null);
  const footerRef = useRef<HTMLDivElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const hasStarted = useRef(false);
  const [focus] = useState(() => new WireFocus());

  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState(initialTable);
  const [opened, setOpened] = useState(initialTable);
  const [allColumns, setAllColumns] = useState(saved.allColumns);
  const [showShared, setShowShared] = useState(saved.showShared);
  const [listOpen, setListOpen] = useState(false);

  const laidOutAll = useDeferredValue(allColumns);
  const aspect = useDeferredValue(ASPECT[device]);
  const model = useMemo(() => buildSchemaModel(graph, schema), [graph, schema]);
  const groups = useMemo(() => groupTables(model), [model]);
  const layout = useMemo(
    () => layoutSchema(model, groups, { allColumns: laidOutAll, aspect }),
    [model, groups, laidOutAll, aspect],
  );
  const colours = useMemo(() => {
    const isUsual = laidOutAll === USUAL_LAYOUT.allColumns && aspect === USUAL_LAYOUT.aspect;
    return colourLinks(model, (isUsual ? layout : layoutSchema(model, groups, USUAL_LAYOUT)).wires);
  }, [model, groups, layout, laidOutAll, aspect]);
  const tints = useMemo(
    () =>
      new Map(
        groups.map((group, i) => [
          group.key,
          { "--hue": HUES[i % HUES.length], "--chroma": group.name === null ? 0 : 0.085 } as CSSProperties,
        ]),
      ),
    [groups],
  );

  const selected = picked !== null && model.tables.has(picked) ? picked : null;
  const inDialog = opened !== null && model.tables.has(opened) ? opened : null;
  const searching = query.trim() !== "";
  const hits = useMemo(
    () => new Set([...model.tables.keys()].filter((name) => matchesName(name, query))),
    [model, query],
  );
  const far = view.k < ROWS_FROM;
  const drawnWires = useMemo(
    () => (showShared ? layout.wires : layout.wires.filter(({ link }) => !link.toSharedTable)),
    [layout, showShared],
  );
  const lightWires = useCallback(
    (isLit: (link: SchemaLink) => boolean, dimming: Dimming, flowing = false) => {
      const spread = { cards: layout.cards, gap: far ? FAR_LINE_GAP : LINE_GAP };
      const wires = layout.wires.filter(({ link }) => isLit(link));
      return lightUp(wires, colours, { dimming, flowing, spread });
    },
    [layout, colours, far],
  );
  const lines = useWirePointer({
    viewport,
    focus,
    wires: drawnWires,
    lightLinks: (links) => {
      const ids = new Set(links.map(({ id }) => id));
      return lightWires(({ id }) => ids.has(id), "all", true);
    },
    lightTable: (name) => lightWires(({ from, to }) => from === name || to === name, "lines"),
  });
  useLayoutEffect(() => {
    const own = ({ from, to }: SchemaLink) => from === selected || to === selected;
    focus.rest(selected === null ? null : lightWires(own, "all"));
  }, [focus, selected, lightWires]);

  useLayoutEffect(() => {
    const save = () => writeSavedView(viewName, { place: viewport.place() });
    const stop = viewport.subscribe(save);
    return () => {
      save();
      stop();
    };
  }, [viewport, viewName]);
  useEffect(() => viewport.attach(stageRef.current!), [viewport]);
  useEffect(() => {
    const isPhone = device === "phone";
    viewport.setContent(layout.width, layout.height, () => ({
      top: (toolsRef.current?.offsetHeight ?? 0) + (isPhone ? 20 : 28),
      bottom: (footerRef.current?.offsetHeight ?? 0) + 24,
      left: isPhone ? 12 : 20,
      right: isPhone ? 12 : 20,
    }));
    if (hasStarted.current) return;
    hasStarted.current = true;
    const card = initialTable === null ? undefined : layout.cards.get(initialTable);
    if (card) viewport.centre(card, 1, false);
    else if (saved.place) viewport.restore(saved.place);
  }, [viewport, layout, initialTable, saved, device]);

  const shownLayout = useRef(layout);
  useEffect(() => {
    if (shownLayout.current === layout) return;
    shownLayout.current = layout;
    const card = selected === null ? undefined : layout.cards.get(selected);
    const { k } = viewport.snapshot();
    if (card && k >= ROWS_FROM) viewport.centre(card, k, false);
    else viewport.fit(false);
  }, [viewport, layout, selected]);

  const goTo = (name: string) => {
    lines.close();
    setOpened(null);
    setPicked(name);
    viewport.centre(layout.cards.get(name)!);
  };
  const openRelations = (name: string) => {
    lines.close();
    setOpened(name);
  };
  const pickFromSearch = (name: string) => {
    setQuery("");
    if (device === "phone") setListOpen(false);
    goTo(name);
    openRelations(name);
  };
  const pickGroup = (key: string) => {
    if (device === "phone") setListOpen(false);
    viewport.frameBox(layout.groups.find((group) => group.key === key)!);
  };
  const onStageClick = (event: MouseEvent) => {
    if (viewport.dragged || event.detail > 1 || lines.click(event)) return;
    const target = event.target as Element;
    const table = target.closest<HTMLElement>("[data-table]")?.dataset.table;
    const group = target.closest<HTMLElement>("[data-group-name]")?.dataset.groupName;
    if (table !== undefined) openRelations(table);
    else if (group !== undefined) pickGroup(group);
    else setPicked(null);
  };

  const detail: CardDetail = view.k < NAMES_FROM ? "block" : far ? "name" : "rows";
  const cards = [...layout.cards.values()].filter((card) => isNearView(card, view));
  const emphasis = (name: string) => {
    if (name === selected) return "selected";
    if (searching) return hits.has(name) ? "near" : "dim";
    return undefined;
  };
  const zoomedIn = layout.width * view.k > view.width * 1.12 || layout.height * view.k > view.height * 1.12;
  const count = (value: number) => ({ count: value, value: formatNumber(value, locale) });

  return (
    <div className="schema-canvas relative flex min-h-0 min-w-0 flex-1">
      {listOpen && (
        <TableDirectory
          model={model}
          groups={groups}
          query={query}
          hits={hits}
          selected={selected}
          onQuery={setQuery}
          onPickTable={pickFromSearch}
          onPickGroup={pickGroup}
          onClose={() => setListOpen(false)}
        />
      )}
      <div className="relative min-w-0 flex-1 overflow-hidden">
        <div
          ref={toolsRef}
          className={`pointer-events-none absolute top-3 right-3 left-3 z-10 flex flex-wrap items-center gap-2 tablet:top-4 tablet:right-4 tablet:left-4`}
        >
          <CanvasTools
            search={<TableSearch query={query} hits={[...hits]} showHits onQuery={setQuery} onPick={pickFromSearch} />}
            listOpen={listOpen}
            allColumns={allColumns}
            hasShared={model.links.some((link) => link.toSharedTable)}
            showShared={showShared}
            summary={t("schema.summary", {
              ...count(model.tables.size),
              links: t("schema.links", count(model.links.length)),
            })}
            onOpenList={() => setListOpen(true)}
            onAllColumns={(next) => {
              setAllColumns(next);
              writeSavedView(viewName, { allColumns: next });
            }}
            onShowShared={(next) => {
              setShowShared(next);
              writeSavedView(viewName, { showShared: next });
            }}
          />
          <ZoomTools
            percent={`${Math.round(view.k * 100)}%`}
            onZoom={(factor) => viewport.zoomBy(factor)}
            onShowAll={() => viewport.fit()}
            className="ml-auto max-tablet:hidden"
          />
        </div>
        <div
          ref={stageRef}
          role="group"
          tabIndex={0}
          aria-label={t("schema.canvas")}
          aria-describedby="schema-canvas-help"
          className="schema-stage absolute inset-0 overflow-hidden -outline-offset-2"
          onClick={onStageClick}
          onKeyDown={(event) =>
            moveWithKeys(event, viewport, {
              Escape: () => (lines.asked ? lines.close() : setPicked(null)),
              Enter: () => selected !== null && openRelations(selected),
            })
          }
          {...lines.handlers}
        >
          <p id="schema-canvas-help" className="sr-only">
            {t("schema.canvasHelp")}
          </p>
          <div aria-hidden data-world data-detail={detail === "block" ? "map" : undefined} className="schema-world">
            {layout.groups.map((group) => (
              <div
                key={group.key}
                className="schema-group"
                style={{
                  ...tints.get(group.key),
                  left: group.x,
                  top: group.y,
                  width: group.width,
                  height: group.height,
                }}
              >
                <div
                  className="schema-group-name"
                  data-group-name={group.key}
                  data-unlinked={group.name === null || undefined}
                >
                  {group.name === null ? t("schema.unlinked") : breakableName(group.name)}
                  <span>{formatNumber(group.count, locale)}</span>
                </div>
              </div>
            ))}
            <svg
              width={layout.width}
              height={layout.height}
              className="pointer-events-none absolute top-0 left-0 overflow-visible"
            >
              <Wires wires={drawnWires} colours={colours} far={far} dim={searching} />
              <LitWires focus={focus} colours={colours} far={far} />
            </svg>
            {cards.map((card) => {
              const table = model.tables.get(card.name)!;
              const hidden = detail === "rows" ? table.columns.length - shownColumns(table, laidOutAll).length : 0;
              return (
                <TableCard
                  key={card.name}
                  table={table}
                  schema={schema}
                  card={card}
                  allColumns={laidOutAll}
                  detail={detail}
                  emphasis={emphasis(card.name)}
                  tint={tints.get(card.group)!}
                  more={hidden > 0 ? t("schema.moreColumns", count(hidden)) : null}
                  focus={focus}
                />
              );
            })}
          </div>
        </div>
        <div
          ref={footerRef}
          className={`pointer-events-none absolute right-3 bottom-3 left-3 flex items-end gap-2 tablet:right-4 tablet:bottom-4 tablet:left-4`}
        >
          <Legend />
          <ZoomTools
            onZoom={(factor) => viewport.zoomBy(factor)}
            onShowAll={() => viewport.fit()}
            className="ml-auto tablet:hidden"
          />
        </div>
        {zoomedIn && device !== "phone" && (
          <div className={`pointer-events-none absolute right-4 bottom-4`}>
            <Minimap layout={layout} selected={selected} viewport={viewport} />
          </div>
        )}
        <LineLabel focus={focus} colours={colours} />
        {lines.asked && (
          <RelationPopover
            key={lines.asked.id}
            asked={lines.asked}
            model={model}
            colours={colours}
            stage={stageRef}
            onShow={lines.show}
            onGo={goTo}
            onRelations={openRelations}
            onClose={lines.close}
          />
        )}
        {inDialog !== null && (
          <RelationsDialog
            key={inDialog}
            model={model}
            schema={schema}
            table={inDialog}
            colours={colours}
            tintOf={(name) => tints.get(layout.cards.get(name)!.group)!}
            onOpen={onOpenTable}
            onGo={goTo}
            onClose={() => setOpened(null)}
            onReturnLost={() => stageRef.current?.focus({ preventScroll: true })}
          />
        )}
        <p role="status" className="sr-only">
          {searching ? t("schema.matches", count(hits.size)) : selected}
        </p>
      </div>
    </div>
  );
}

function isNearView(card: { x: number; y: number; width: number; height: number }, view: Settled): boolean {
  if (view.width === 0) return true;
  const { x, y, k, width, height } = view;
  return (
    card.x * k + x < width + OVERSCAN &&
    (card.x + card.width) * k + x > -OVERSCAN &&
    card.y * k + y < height + OVERSCAN &&
    (card.y + card.height) * k + y > -OVERSCAN
  );
}
