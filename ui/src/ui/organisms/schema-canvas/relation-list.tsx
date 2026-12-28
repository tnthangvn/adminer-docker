import { Info } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import type { SchemaLink, SchemaModel } from "@/client/schema-layout/model";
import { describeRelations, linkLabel, type Relation } from "@/client/schema-layout/relations";
import { LineSwatch } from "@/ui/organisms/schema-canvas/line-label";
import { ColumnIcon, columnReference, columnTone } from "@/ui/organisms/schema-canvas/table-card";
import { cn } from "@/ui/utils";

const LINE =
  "flex min-h-11 w-full items-center gap-2 px-4 text-left font-mono text-[13px] desktop:min-h-7 desktop:text-xs";

type RelationListProps = {
  model: SchemaModel;
  schema: string;
  name: string;
  colours: ReadonlyMap<string, number>;
  onPick: (table: string) => void;
  onAsk: (link: SchemaLink, at: Element) => void;
  onPoint: (link: SchemaLink | null) => void;
};

export function RelationList({ model, schema, name, colours, onPick, onAsk, onPoint }: RelationListProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const table = model.tables.get(name)!;
  const { references, referencedBy, manyToMany, outside } = describeRelations(model, name);
  const links = new Map([...table.incoming, ...table.outgoing].map((link) => [link.id, link]));

  const relations = (title: string, items: Relation[]) =>
    items.length > 0 && (
      <Section title={title} count={formatNumber(items.length, locale)}>
        {items.map((item) => {
          const link = links.get(item.id);
          const point = link && {
            onPointerEnter: () => onPoint(link),
            onPointerLeave: () => onPoint(null),
            onFocus: () => onPoint(link),
            onBlur: () => onPoint(null),
          };
          return (
            <li key={item.id} className="flex items-center hover:bg-raise" {...point}>
              <button
                type="button"
                onClick={() => onPick(item.table)}
                className={cn(LINE, "min-w-0 flex-1 focus-visible:-outline-offset-2", link && "pr-2")}
              >
                {link ? <LineSwatch colour={colours.get(link.id) ?? 0} /> : <span className="w-3.5 shrink-0" />}
                <span className="w-[26px] shrink-0">{item.kind}</span>
                <span className="max-w-[60%] shrink-0 truncate text-link" title={item.table}>
                  {item.table}
                </span>
                <span className="ml-auto truncate text-[11px] text-muted" title={item.via}>
                  {item.kind === "n-n" ? t("schema.details.via", { name: item.via }) : item.via}
                </span>
              </button>
              {link && (
                <button
                  type="button"
                  aria-label={t("schema.relation.about", { relation: linkLabel(link) })}
                  title={t("schema.relation.title")}
                  onClick={(event) => onAsk(link, event.currentTarget)}
                  className="mr-1.5 flex size-11 shrink-0 items-center justify-center rounded-[5px] text-muted hover:text-fg focus-visible:-outline-offset-2 desktop:size-7"
                >
                  <Info aria-hidden className="size-4 desktop:size-3.5" />
                </button>
              )}
            </li>
          );
        })}
      </Section>
    );

  return (
    <aside
      aria-label={t("schema.details.title")}
      className="min-h-0 overflow-y-auto border-edge pb-4 [scrollbar-width:thin] max-desktop:flex-1 max-desktop:border-t desktop:w-[340px] desktop:border-l"
    >
      {relations(t("schema.details.referencedBy"), referencedBy)}
      {relations(t("schema.details.references"), references)}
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
              <span className="max-w-[60%] shrink-0 truncate" title={column.name}>
                {column.name}
              </span>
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
