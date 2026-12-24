import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { ForeignKey, StructureColumn } from "@/client/api/generated/model";
import { cellColor } from "@/ui/cell-color";
import { Cell, HeaderCell, RowHeaderCell, Table } from "@/ui/primitives/table";
import { cn } from "@/ui/utils";

const ROW =
  "group max-tablet:grid max-tablet:min-h-14 max-tablet:grid-cols-2 max-tablet:content-center max-tablet:gap-x-3 max-tablet:gap-y-0.5 max-tablet:border-b max-tablet:border-rule max-tablet:px-4 max-tablet:py-2";
const CELL =
  "py-1.5 whitespace-normal wrap-anywhere max-tablet:block max-tablet:h-auto max-tablet:border-0 max-tablet:bg-transparent! max-tablet:p-0";
const NOTE = "block font-sans text-[11px] text-muted";

type ColumnTableProps = {
  columns: StructureColumn[];
  foreignKeys: ForeignKey[];
  linkTo: (schema: string, table: string) => ReactNode;
};

export function ColumnTable({ columns, foreignKeys, linkTo }: ColumnTableProps) {
  const { t } = useTranslation();
  if (columns.length === 0) return <p className="p-4 text-muted tablet:p-5">{t("structure.noColumns")}</p>;

  return (
    <Table aria-label={t("structure.column")} className="self-start max-tablet:block">
      <thead className="max-tablet:sr-only">
        <tr>
          <HeaderCell className="w-[34%] tablet:pl-5">{t("structure.column")}</HeaderCell>
          <HeaderCell className="w-[26%]">{t("structure.type")}</HeaderCell>
          <HeaderCell className="w-[10%]">{t("structure.null")}</HeaderCell>
          <HeaderCell className="w-[30%]">{t("structure.keyOrDefault")}</HeaderCell>
        </tr>
      </thead>
      <tbody className="max-tablet:block">
        {columns.map((column) => {
          const { name, type, kind, nullable, comment, enumValues, collation } = column;
          return (
            <tr key={name} className={ROW}>
              <RowHeaderCell className={cn(CELL, cellColor(kind), "max-tablet:text-sm tablet:pl-5")}>
                {name}
                {comment && <span className={NOTE}>{comment}</span>}
              </RowHeaderCell>
              <Cell className={cn(CELL, "max-tablet:text-right max-tablet:text-[13px]")}>
                {type}
                {enumValues && <span className={NOTE}>{enumValues.join(", ")}</span>}
                {collation && <span className={NOTE}>{t("structure.collation", { name: collation })}</span>}
              </Cell>
              <Cell
                className={cn(
                  CELL,
                  "text-muted max-tablet:col-start-2 max-tablet:row-start-2 max-tablet:text-right max-tablet:empty:hidden",
                )}
              >
                {nullable && "null"}
              </Cell>
              <Cell className={cn(CELL, "max-tablet:col-start-1 max-tablet:row-start-2 max-tablet:empty:hidden")}>
                {factsOf(column)}
              </Cell>
            </tr>
          );
        })}
      </tbody>
    </Table>
  );

  function factsOf({ name, primaryKey, identity, generated, default: value }: StructureColumn): ReactNode {
    const targets = new Map(
      foreignKeys
        .filter(({ columns: names }) => names.includes(name))
        .map((key) => [JSON.stringify([key.referencedSchema, key.referencedTable]), key]),
    );
    const isComputed = generated && !identity;
    return (
      <>
        {primaryKey && <Fact>{t("structure.primaryKey")}</Fact>}
        {[...targets].map(([id, { referencedSchema, referencedTable }]) => (
          <Fact key={id}>
            <span className="text-muted">→</span> {linkTo(referencedSchema, referencedTable)}
          </Fact>
        ))}
        {identity && <Fact isMuted>{t(`structure.identity.${identity}`)}</Fact>}
        {value && (
          <Fact>
            <span className="font-sans text-muted">{t(isComputed ? "structure.computed" : "structure.default")}</span>{" "}
            {value}
          </Fact>
        )}
      </>
    );
  }
}

function Fact({ isMuted = false, children }: { isMuted?: boolean; children: ReactNode }) {
  return <span className={cn("block", isMuted && "font-sans text-muted")}>{children}</span>;
}
