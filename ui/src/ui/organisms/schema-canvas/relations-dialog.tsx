import { ArrowLeft, X } from "lucide-react";
import { type CSSProperties, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import type { SchemaModel } from "@/client/schema-layout/model";
import { neighbourTables } from "@/client/schema-layout/neighbours";
import { RelationList } from "@/ui/organisms/schema-canvas/relation-list";
import { RelationsDiagram, type RelationsHandle } from "@/ui/organisms/schema-canvas/relations-diagram";
import { Button } from "@/ui/primitives/button";
import { Dialog } from "@/ui/primitives/dialog";

export type TableView = "data" | "structure";

const ICON_BUTTON =
  "flex size-11 shrink-0 items-center justify-center rounded-[5px] text-muted hover:bg-raise hover:text-fg desktop:size-8";

type RelationsDialogProps = {
  model: SchemaModel;
  schema: string;
  table: string;
  colours: ReadonlyMap<string, number>;
  tintOf: (table: string) => CSSProperties;
  onOpen: (table: string, view: TableView) => void;
  onGo: (table: string) => void;
  onClose: () => void;
  onReturnLost: () => void;
};

export function RelationsDialog({
  model,
  schema,
  table,
  colours,
  tintOf,
  onOpen,
  onGo,
  onClose,
  onReturnLost,
}: RelationsDialogProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const [path, setPath] = useState([table]);
  const shown = useRef(path);
  const diagram = useRef<RelationsHandle>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const trail = useRef<HTMLOListElement>(null);
  const name = path.at(-1)!;
  const node = model.tables.get(name)!;

  const focusHeading = () => heading.current?.focus({ preventScroll: true });

  useEffect(() => {
    if (shown.current === path) return;
    shown.current = path;
    focusHeading();
    if (trail.current) trail.current.scrollLeft = trail.current.scrollWidth;
  }, [path]);

  const { pointsHere, pointedAt } = neighbourTables(model, name);
  const count = (value: number) => ({ count: value, value: formatNumber(value, locale) });
  const hasRelations = node.incoming.length + node.outgoing.length + node.outside.length > 0;
  const summary = [
    node.joins &&
      t(node.joins[0] === node.joins[1] ? "schema.details.joinsItself" : "schema.details.joins", {
        first: node.joins[0],
        second: node.joins[1],
      }),
    node.kind === "partitionedTable" && t("schema.details.partitioned"),
    hasRelations
      ? `${t("schema.relations.pointsHere", count(pointsHere.length))}, ${t("schema.relations.pointedAt", count(pointedAt.length))}`
      : t("schema.relations.none"),
    node.outgoing.some((link) => link.to === name) && t("schema.relations.itself"),
    node.outside.length > 0 && t("schema.relations.outside", count(node.outside.length)),
  ]
    .filter(Boolean)
    .join(". ");
  const title = t("schema.relations.title", { table: name });

  return (
    <Dialog label={title} description={summary} onClose={onClose} onOpened={focusHeading} onReturnLost={onReturnLost}>
      <header className="border-b border-edge px-4 pt-3 pb-3 tablet:px-5">
        <div className="flex items-center gap-1.5">
          {path.length > 1 && (
            <button
              type="button"
              aria-label={t("schema.relations.back", { table: path.at(-2) })}
              title={t("schema.relations.back", { table: path.at(-2) })}
              onClick={() => setPath(path.slice(0, -1))}
              className={`${ICON_BUTTON} -ml-2`}
            >
              <ArrowLeft aria-hidden className="size-4" />
            </button>
          )}
          <h2 ref={heading} tabIndex={-1} className="min-w-0 flex-1 text-base font-semibold wrap-anywhere outline-none">
            {title}
          </h2>
          <button
            type="button"
            aria-label={t("schema.relations.close")}
            title={t("schema.relations.close")}
            onClick={onClose}
            className={`${ICON_BUTTON} -mr-2`}
          >
            <X aria-hidden className="size-4" />
          </button>
        </div>
        {path.length > 1 && (
          <nav aria-label={t("schema.relations.path")}>
            <ol
              ref={trail}
              className="flex items-center gap-1 overflow-x-auto font-mono text-xs whitespace-nowrap [scrollbar-width:none]"
            >
              {path.map((step, i) => (
                <li key={i} className="flex shrink-0 items-center gap-1">
                  {i > 0 && (
                    <span aria-hidden className="text-muted">
                      ›
                    </span>
                  )}
                  {i < path.length - 1 ? (
                    <button
                      type="button"
                      onClick={() => setPath(path.slice(0, i + 1))}
                      className="min-h-11 px-0.5 text-link hover:underline focus-visible:-outline-offset-2 desktop:min-h-6"
                    >
                      {step}
                    </button>
                  ) : (
                    <span aria-current="true" className="px-0.5 text-here">
                      {step}
                    </span>
                  )}
                </li>
              ))}
            </ol>
          </nav>
        )}
        <div className="mt-1.5 flex flex-wrap items-center gap-x-4 gap-y-2.5">
          <p role="status" className="min-w-0 flex-1 basis-60 text-xs text-muted wrap-anywhere">
            {summary}
          </p>
          <div className="flex gap-2 max-tablet:w-full max-tablet:*:flex-auto max-tablet:*:px-2 max-tablet:*:text-[13px]">
            <Button onClick={() => onOpen(name, "data")}>{t("schema.details.data")}</Button>
            <Button onClick={() => onOpen(name, "structure")}>{t("schema.details.structure")}</Button>
            <Button onClick={() => onGo(name)}>{t("schema.relations.showOnDiagram")}</Button>
          </div>
        </div>
      </header>
      <div className="flex min-h-0 flex-1 max-desktop:flex-col">
        <RelationsDiagram
          key={name}
          ref={diagram}
          model={model}
          schema={schema}
          name={name}
          colours={colours}
          tintOf={tintOf}
          onPick={(next) => setPath([...path, next])}
          onGo={onGo}
        />
        <RelationList
          key={`list ${name}`}
          model={model}
          schema={schema}
          name={name}
          colours={colours}
          onPick={(next) => next !== name && setPath([...path, next])}
          onAsk={(link, at) => diagram.current?.ask(link, at)}
          onPoint={(link) => diagram.current?.point(link)}
        />
      </div>
    </Dialog>
  );
}
