import { X } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import type { SchemaModel } from "@/client/schema-layout/model";
import { describeRelations, type Relation } from "@/client/schema-layout/relations";
import { ColumnIcon, columnReference, columnTone } from "@/ui/organisms/schema-canvas/table-card";
import { Button } from "@/ui/primitives/button";
import { cn } from "@/ui/utils";

const LINE =
  "flex min-h-11 w-full items-center gap-2 px-4 text-left font-mono text-[13px] desktop:min-h-6 desktop:text-xs";

export type TableView = "data" | "structure";

type TableDetailsProps = {
  model: SchemaModel;
  schema: string;
  name: string;
  onPick: (table: string) => void;
  onZoom: () => void;
  onOpen: (view: TableView) => void;
  onClose: () => void;
};

export function TableDetails({ model, schema, name, onPick, onZoom, onOpen, onClose }: TableDetailsProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const table = model.tables.get(name)!;
  const { references, referencedBy, manyToMany, outside } = describeRelations(model, name);
  const links = table.outgoing.length + table.incoming.length;
  const summary = table.joins
    ? t("schema.details.joins", { first: table.joins[0], second: table.joins[1] })
    : [
        table.kind === "partitionedTable" && t("schema.details.partitioned"),
        t("schema.details.columns", {
          count: table.columns.length,
          value: formatNumber(table.columns.length, locale),
        }),
        t("schema.links", { count: links, value: formatNumber(links, locale) }),
      ]
        .filter(Boolean)
        .join(", ");

  const relations = (title: string, items: Relation[]) =>
    items.length > 0 && (
      <Section title={title} count={formatNumber(items.length, locale)}>
        {items.map((item) => (
          <li key={item.id}>
            <button type="button" onClick={() => onPick(item.table)} className={cn(LINE, "hover:bg-raise")}>
              <span className="w-[26px] shrink-0">{item.kind}</span>
              <span className="max-w-[60%] shrink-0 truncate text-link">{item.table}</span>
              <span className="ml-auto truncate text-[11px] text-muted">
                {item.kind === "n-n" ? t("schema.details.via", { name: item.via }) : item.via}
              </span>
            </button>
          </li>
        ))}
      </Section>
    );

  return (
    <aside
      aria-label={t("schema.details.title")}
      className="absolute inset-x-0 bottom-0 z-10 flex h-[48%] flex-col rounded-t-[14px] border-t border-edge bg-panel shadow-[0_-12px_32px_-12px_var(--shadow)] tablet:top-0 tablet:left-auto tablet:h-auto tablet:w-80 tablet:rounded-none tablet:border-t-0 tablet:border-l tablet:shadow-none"
    >
      <div className="border-b border-edge px-4 pt-3.5 pb-3">
        <div className="flex items-start gap-2">
          <h2 className="min-w-0 flex-1 font-mono text-sm leading-5 font-medium break-words text-here">{name}</h2>
          <button
            type="button"
            aria-label={t("schema.details.close")}
            title={t("schema.details.close")}
            onClick={onClose}
            className="-mt-3 -mr-3 flex size-11 shrink-0 items-center justify-center rounded-[5px] text-muted hover:bg-raise hover:text-fg desktop:-mt-1 desktop:-mr-1.5 desktop:size-7"
          >
            <X aria-hidden className="size-4" />
          </button>
        </div>
        <p className="mt-0.5 mb-2.5 text-xs break-words text-muted">{summary}</p>
        <div className="flex gap-2">
          <Button onClick={() => onOpen("data")}>{t("schema.details.data")}</Button>
          <Button onClick={() => onOpen("structure")}>{t("schema.details.structure")}</Button>
          <Button onClick={onZoom}>{t("schema.details.zoom")}</Button>
        </div>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto pb-4 [scrollbar-width:thin]">
        {relations(t("schema.details.references"), references)}
        {relations(t("schema.details.referencedBy"), referencedBy)}
        {relations(t("schema.details.manyToMany"), manyToMany)}
        {outside.length > 0 && (
          <Section title={t("schema.details.outside")} count={formatNumber(outside.length, locale)}>
            {outside.map((item) => (
              <li key={item.id} className={LINE}>
                <span className="max-w-[65%] shrink-0 truncate">
                  {item.schema === schema ? item.table : `${item.schema}.${item.table}`}
                </span>
                <span className="ml-auto truncate text-[11px] text-muted">{item.via}</span>
              </li>
            ))}
          </Section>
        )}
        <Section title={t("schema.details.columnList")} count={formatNumber(table.columns.length, locale)}>
          {table.columns.map((column) => {
            const reference = columnReference(table, column.name, schema);
            return (
              <li key={column.name} className={cn(LINE, "min-h-8 desktop:min-h-5")}>
                <ColumnIcon column={column} reference={reference} />
                <span className="shrink-0 truncate max-w-[60%]">{column.name}</span>
                {column.primaryKey && <span className="sr-only">{t("schema.details.primaryKey")}</span>}
                {reference !== null && <span className="sr-only">{t("schema.details.foreignKey")}</span>}
                <span className={cn("ml-auto truncate", columnTone(column.type))}>
                  {column.type}
                  {column.nullable && ` ${t("schema.details.nullable")}`}
                </span>
              </li>
            );
          })}
        </Section>
      </div>
    </aside>
  );
}

function Section({ title, count, children }: { title: string; count: string; children: ReactNode }) {
  return (
    <section>
      <h3 className="mx-4 mt-3.5 mb-1 text-xs font-semibold">
        {title} <span className="font-normal text-muted">{count}</span>
      </h3>
      <ul>{children}</ul>
    </section>
  );
}
