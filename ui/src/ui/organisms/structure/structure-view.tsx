import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import type { Structure, TableIndex } from "@/client/api/generated/model";
import { structurePath, type TableAddress } from "@/client/paths";
import { referencedTable } from "@/client/table-data/referenced-table";
import { ColumnTable } from "@/ui/organisms/structure/column-table";
import { SqlBlock } from "@/ui/organisms/structure/sql-block";
import { cn } from "@/ui/utils";

const NAME = "mt-0.5 block text-[11px] text-muted wrap-anywhere";
const LINK = "text-link wrap-anywhere hover:underline max-desktop:-my-2 max-desktop:py-2";

export function StructureView({ address, structure }: { address: TableAddress; structure: Structure }) {
  const { t } = useTranslation();
  const { kind, comment, columns, indexes, foreignKeys, referencedBy, checks, triggers, partitions } = structure;
  const { partitionKey, viewDefinition, createSql } = structure;
  const isView = kind === "view" || kind === "materializedView";
  const hasDetails = !isView || indexes.length + checks.length + triggers.length > 0;
  const linkTo = (schema: string, table: string) => (
    <Link to={structurePath(referencedTable(address, { schema, table }))} className={LINK}>
      {schema === address.schema ? table : `${schema}.${table}`}
    </Link>
  );

  return (
    <div className="min-h-0 flex-1 overflow-auto">
      {comment && (
        <p className="max-w-[80ch] px-4 py-3 whitespace-pre-line text-muted wrap-anywhere tablet:px-5">{comment}</p>
      )}
      <div
        className={cn(
          "border-b border-edge",
          hasDetails && "desktop:grid desktop:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]",
        )}
      >
        <ColumnTable columns={columns} foreignKeys={foreignKeys} linkTo={linkTo} />
        {hasDetails && (
          <div className="grid content-start gap-x-8 gap-y-6 px-4 py-5 text-[13px] max-desktop:border-t max-desktop:border-edge tablet:max-desktop:grid-cols-2 tablet:px-5 desktop:border-l desktop:border-edge desktop:py-4 desktop:text-xs">
            <Section title={t("structure.references")} isShown={!isView}>
              {foreignKeys.map(({ name, columns, referencedSchema, referencedTable, referencedColumns, ...rules }) => (
                <Item key={name} note={ruleText(rules)}>
                  {columns.join(", ")} <span className="text-muted">→</span> {linkTo(referencedSchema, referencedTable)}{" "}
                  <span className="text-muted">({referencedColumns.join(", ")})</span>
                </Item>
              ))}
            </Section>
            <Section title={t("structure.referencedBy")} isShown={!isView}>
              {referencedBy.map(({ schema, table, name, columns }) => (
                <Item key={JSON.stringify([schema, table, name])}>
                  {linkTo(schema, table)} <span className="text-muted">({columns.join(", ")})</span>
                </Item>
              ))}
            </Section>
            <Section title={t("structure.indexes")} isShown={!isView}>
              {indexes.map((index) => (
                <Item key={index.name} note={`${t(`structure.index.${indexKind(index)}`)}${methodText(index)}`}>
                  {index.columns.join(", ")}
                  {conditionOf(index) && <span className="text-muted"> {conditionOf(index)}</span>}
                  <span className={NAME}>{index.name}</span>
                </Item>
              ))}
            </Section>
            <Section title={t("structure.checks")}>
              {checks.map(({ name, definition }) => (
                <Item key={name}>
                  {definition}
                  <span className={NAME}>{name}</span>
                </Item>
              ))}
            </Section>
            <Section title={t("structure.triggers")}>
              {triggers.map(({ name, definition }) => (
                <Item key={name}>
                  {definition}
                  <span className={NAME}>{name}</span>
                </Item>
              ))}
            </Section>
            <Section
              title={t("structure.partitions")}
              hint={partitionKey && t("structure.splitBy", { key: partitionKey })}
              none={t("structure.noPartitions")}
              isShown={Boolean(partitionKey)}
            >
              {partitions.map((name) => (
                <Item key={name}>{linkTo(address.schema, name)}</Item>
              ))}
            </Section>
          </div>
        )}
      </div>
      <div className="flex flex-col gap-6 px-4 py-5 tablet:px-5">
        {viewDefinition && <SqlBlock title={t("structure.viewDefinition")} sql={viewDefinition} />}
        <SqlBlock title={t("structure.createSql")} sql={createSql} />
      </div>
    </div>
  );
}

function ruleText({ onUpdate, onDelete }: { onUpdate: string; onDelete: string }): string {
  return [
    ["on delete", onDelete],
    ["on update", onUpdate],
  ]
    .filter(([, action]) => action !== "NO ACTION")
    .map(([event, action]) => `${event} ${action!.toLowerCase()}`)
    .join(", ");
}

const indexKind = ({ primary, unique }: TableIndex) => (primary ? "primary" : unique ? "unique" : "plain");

const methodText = ({ method }: TableIndex) => (method === "btree" ? "" : `, ${method}`);

const conditionOf = ({ definition }: TableIndex) => / (WHERE \(.*\))$/s.exec(definition)?.[1];

type SectionProps = { title: string; hint?: string | null; none?: string; isShown?: boolean; children: ReactNode[] };

function Section({ title, hint, none, isShown = false, children }: SectionProps) {
  const { t } = useTranslation();
  if (children.length === 0 && !isShown) return null;
  return (
    <section className="min-w-0">
      <h2 className="mb-2 text-[13px] font-semibold">{title}</h2>
      {hint && <p className="mb-2 text-muted wrap-anywhere">{hint}</p>}
      {children.length > 0 ? (
        <ul className="flex flex-col gap-3 desktop:gap-2">{children}</ul>
      ) : (
        <p className="text-muted">{none ?? t("structure.none")}</p>
      )}
    </section>
  );
}

function Item({ note, children }: { note?: string; children: ReactNode }) {
  return (
    <li className="flex gap-2.5 font-mono">
      <div className="min-w-0 flex-1 wrap-anywhere">{children}</div>
      {note && <span className="max-w-[45%] shrink-0 text-right text-muted">{note}</span>}
    </li>
  );
}
