import {
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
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
import { useLocale } from "@/client/hooks/use-locale";
import { groupTables } from "@/client/schema-layout/groups";
import { layoutSchema } from "@/client/schema-layout/layout";
import { buildSchemaModel, type SchemaGraph } from "@/client/schema-layout/model";
import { shownColumns } from "@/client/schema-layout/place";
import { relatedTables } from "@/client/schema-layout/relations";
import { readSavedView, writeSavedView } from "@/client/schema-layout/saved-view";
import { matchesName } from "@/client/table-list";
import { EmptyState } from "@/ui/molecules/empty-state";
import { CanvasTools, ZoomTools } from "@/ui/organisms/schema-canvas/canvas-tools";
import { Legend } from "@/ui/organisms/schema-canvas/legend";
import { Minimap } from "@/ui/organisms/schema-canvas/minimap";
import { breakableName, type CardDetail, TableCard } from "@/ui/organisms/schema-canvas/table-card";
import { TableDetails, type TableView } from "@/ui/organisms/schema-canvas/table-details";
import { TableDirectory } from "@/ui/organisms/schema-canvas/table-directory";
import { TableSearch } from "@/ui/organisms/schema-canvas/table-search";
import { type Device, useDevice } from "@/ui/organisms/schema-canvas/use-device";
import { NAMES_FROM, ROWS_FROM, type Settled, Viewport } from "@/ui/organisms/schema-canvas/viewport";
import { LitWires, Wires } from "@/ui/organisms/schema-canvas/wires";
import "@/ui/organisms/schema-canvas/schema-canvas.css";

const ASPECT: Record<Device, number> = { phone: 0.65, tablet: 0.8, desktop: 1.9 };
const HUES = [195, 305, 150, 20, 265, 120, 340];
const OVERSCAN = 400;
const DETAILS_WIDTH = 320;
const HOVER_MS = 80;
const PAN_STEP = 80;

const ARROWS: Record<string, [number, number]> = {
  ArrowLeft: [PAN_STEP, 0],
  ArrowRight: [-PAN_STEP, 0],
  ArrowUp: [0, PAN_STEP],
  ArrowDown: [0, -PAN_STEP],
};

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
  const hoverTimer = useRef<ReturnType<typeof setTimeout>>(undefined);

  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState(initialTable);
  const [hovered, setHovered] = useState<string | null>(null);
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
  const hot = hovered !== null && model.tables.has(hovered) ? hovered : null;
  const searching = query.trim() !== "";
  const hits = useMemo(
    () => new Set([...model.tables.keys()].filter((name) => matchesName(name, query))),
    [model, query],
  );
  const related = useMemo(() => relatedTables(model, [selected, hot]), [model, selected, hot]);
  const litWires = useMemo(
    () =>
      layout.wires.filter(({ link }) =>
        [selected, hot].some((name) => name !== null && (link.from === name || link.to === name)),
      ),
    [layout, selected, hot],
  );

  const detailsOpen = selected !== null;
  const latest = useRef({ device, detailsOpen });
  useLayoutEffect(() => {
    latest.current = { device, detailsOpen };
  }, [device, detailsOpen]);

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
    viewport.setContent(layout.width, layout.height, () => {
      const { device: current, detailsOpen: open } = latest.current;
      const phone = current === "phone";
      const side = phone ? 12 : 20;
      return {
        top: (toolsRef.current?.offsetHeight ?? 0) + (phone ? 20 : 28),
        bottom:
          phone && open ? stageRef.current!.clientHeight * 0.48 + 12 : (footerRef.current?.offsetHeight ?? 0) + 24,
        left: side,
        right: side + (open && !phone ? DETAILS_WIDTH : 0),
      };
    });
    if (hasStarted.current) return;
    hasStarted.current = true;
    const card = initialTable === null ? undefined : layout.cards.get(initialTable);
    if (card) viewport.centre(card, 1, false);
    else if (saved.place) viewport.restore(saved.place);
  }, [viewport, layout, initialTable, saved]);

  const shownLayout = useRef(layout);
  useEffect(() => {
    if (shownLayout.current === layout) return;
    shownLayout.current = layout;
    const card = selected === null ? undefined : layout.cards.get(selected);
    const { k } = viewport.snapshot();
    if (card && k >= ROWS_FROM) viewport.centre(card, k, false);
    else viewport.fit(false);
  }, [viewport, layout, selected]);
  useEffect(() => viewport.refit(), [viewport, detailsOpen]);
  useEffect(() => () => clearTimeout(hoverTimer.current), []);

  const pick = (name: string, fly: boolean) => {
    setPicked(name);
    setHovered(null);
    latest.current.detailsOpen = true;
    if (fly) viewport.centre(layout.cards.get(name)!);
    else viewport.reveal(layout.cards.get(name)!);
  };
  const pickFromSearch = (name: string) => {
    setQuery("");
    if (device === "phone") setListOpen(false);
    pick(name, true);
  };
  const pickGroup = (key: string) => {
    if (device === "phone") setListOpen(false);
    viewport.frameBox(layout.groups.find((group) => group.key === key)!);
  };
  const closeDetails = () => {
    setPicked(null);
    stageRef.current?.focus({ preventScroll: true });
  };

  const onStageClick = (event: MouseEvent) => {
    if (viewport.dragged || event.detail > 1) return;
    const target = event.target as Element;
    const table = target.closest<HTMLElement>("[data-table]")?.dataset.table;
    const group = target.closest<HTMLElement>("[data-group-name]")?.dataset.groupName;
    if (table !== undefined) pick(table, device === "phone");
    else if (group !== undefined) pickGroup(group);
    else setPicked(null);
  };
  const onStageDoubleClick = () => {
    if (selected !== null) pick(selected, true);
  };
  const onStageOver = (event: PointerEvent) => {
    if (event.pointerType === "touch" || event.buttons) return;
    const name = (event.target as Element).closest<HTMLElement>("[data-table]")?.dataset.table ?? null;
    clearTimeout(hoverTimer.current);
    hoverTimer.current = setTimeout(() => setHovered(name), HOVER_MS);
  };
  const onStageKey = (event: KeyboardEvent) => {
    if (event.target !== event.currentTarget || event.ctrlKey || event.metaKey || event.altKey) return;
    const arrow = ARROWS[event.key];
    if (arrow) viewport.pan(...arrow);
    else if (event.key === "+" || event.key === "=") viewport.zoomBy(1.25);
    else if (event.key === "-") viewport.zoomBy(0.8);
    else if (event.key === "0") viewport.fit();
    else if (event.key === "Escape") setPicked(null);
    else return;
    event.preventDefault();
  };

  const far = view.k < ROWS_FROM;
  const detail: CardDetail = view.k < NAMES_FROM ? "block" : far ? "name" : "rows";
  const cards = [...layout.cards.values()].filter((card) => isNearView(card, view));
  const emphasis = (name: string) => {
    if (name === selected) return "selected";
    if (searching) return hits.has(name) ? "near" : "dim";
    if (related.has(name)) return "near";
    return selected === null ? undefined : "dim";
  };
  const zoomedIn =
    layout.width * view.k > (view.width - (detailsOpen ? DETAILS_WIDTH : 0)) * 1.12 ||
    layout.height * view.k > view.height * 1.12;
  const count = (value: number) => ({ count: value, value: formatNumber(value, locale) });
  const besideDetails = detailsOpen ? "tablet:right-[336px]" : "";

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
          className={`pointer-events-none absolute top-3 right-3 left-3 z-10 flex flex-wrap items-center gap-2 tablet:top-4 tablet:right-4 tablet:left-4 ${besideDetails}`}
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
          onDoubleClick={onStageDoubleClick}
          onPointerOver={onStageOver}
          onPointerLeave={() => {
            clearTimeout(hoverTimer.current);
            setHovered(null);
          }}
          onKeyDown={onStageKey}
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
              <Wires
                wires={layout.wires}
                width={layout.width}
                far={far}
                showShared={showShared}
                dim={selected !== null || hot !== null || searching}
              />
              <LitWires wires={litWires} far={far} />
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
                />
              );
            })}
          </div>
        </div>
        <div
          ref={footerRef}
          className={`pointer-events-none absolute right-3 bottom-3 left-3 flex items-end gap-2 tablet:right-4 tablet:bottom-4 tablet:left-4 ${besideDetails}`}
        >
          <Legend />
          <ZoomTools
            onZoom={(factor) => viewport.zoomBy(factor)}
            onShowAll={() => viewport.fit()}
            className="ml-auto tablet:hidden"
          />
        </div>
        {zoomedIn && device !== "phone" && (
          <div className={`pointer-events-none absolute right-4 bottom-4 ${besideDetails}`}>
            <Minimap layout={layout} selected={selected} viewport={viewport} />
          </div>
        )}
        {selected !== null && (
          <TableDetails
            key={selected}
            model={model}
            schema={schema}
            name={selected}
            onPick={(name) => pick(name, true)}
            onZoom={() => viewport.centre(layout.cards.get(selected)!)}
            onOpen={(target) => onOpenTable(selected, target)}
            onClose={closeDetails}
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
