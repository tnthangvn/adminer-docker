import { ArrowRight, KeyRound } from "lucide-react";
import { type CSSProperties, memo, useSyncExternalStore } from "react";
import type { SchemaCard } from "@/client/schema-layout/layout";
import type { SchemaColumn, TableNode } from "@/client/schema-layout/model";
import { shownColumns } from "@/client/schema-layout/place";
import type { WireFocus } from "@/ui/organisms/schema-canvas/wire-focus";
import { lineColour } from "@/ui/organisms/schema-canvas/wires";
import { cn } from "@/ui/utils";

export type Emphasis = "selected" | "near" | "dim";
export type CardDetail = "block" | "name" | "rows";

const LONGEST_FONT = 34;
const SHORTEST_FONT = 14;
const LETTER = 0.6;
const MOST_MARKS = 12;

export function columnTone(type: string): string {
  if (/^(small|big)?(int|serial)|^(numeric|decimal|real|double|float|money)/i.test(type)) return "text-num";
  if (/^(varchar|character|char|text|citext|bpchar)/i.test(type)) return "text-str";
  if (/^(date|time|interval)/i.test(type)) return "text-date";
  return "text-muted";
}

export function breakableName(name: string): string {
  return name.replace(/([_\-.])|(?<=\p{Ll})(?=\p{Lu})/gu, "$1\u200b");
}

function fittingFont(name: string, width: number, height: number): number {
  const parts = breakableName(name).split("\u200b");
  const room = width - 20;
  for (let size = LONGEST_FONT; size > SHORTEST_FONT; size -= 1) {
    let lines = 1;
    let used = 0;
    let fits = true;
    for (const part of parts) {
      const length = part.length * size * LETTER;
      if (length > room) fits = false;
      if (used + length > room) {
        lines += 1;
        used = 0;
      }
      used += length;
    }
    if (fits && lines * size * 1.14 <= height - 10) return size;
  }
  return SHORTEST_FONT;
}

export function columnReference(table: TableNode, column: string, schema: string): string | null {
  const key = table.foreignKeys.find(({ columns }) => columns.includes(column));
  if (!key) return null;
  return key.referencedSchema === schema ? key.referencedTable : `${key.referencedSchema}.${key.referencedTable}`;
}

export function ColumnIcon({ column, reference }: { column: SchemaColumn; reference: string | null }) {
  const className = "size-3 shrink-0";
  if (column.primaryKey) return <KeyRound aria-hidden className={cn(className, "text-muted")} />;
  if (reference !== null) return <ArrowRight aria-hidden className={cn(className, "text-link")} />;
  return <span className={className} />;
}

type TableCardProps = {
  table: TableNode;
  schema: string;
  card: SchemaCard;
  allColumns: boolean;
  detail: CardDetail;
  emphasis?: Emphasis;
  tint: CSSProperties;
  more: string | null;
  focus: WireFocus;
};

export const TableCard = memo(function TableCard({
  table,
  schema,
  card,
  allColumns,
  detail,
  emphasis,
  tint,
  more,
  focus,
}: TableCardProps) {
  const { name } = table;
  const marks = useSyncExternalStore(focus.subscribe, () => focus.marksOf(name));
  const style: Record<string, string | number | undefined> = {
    ...(tint as Record<string, string | number>),
    left: card.x,
    top: card.y,
    width: card.width,
    height: card.height,
    "--fit": detail === "name" ? `${fittingFont(name, card.width, card.height)}px` : undefined,
  };

  return (
    <div
      className="schema-card"
      data-table={name}
      data-emphasis={emphasis}
      data-lit={marks !== undefined || undefined}
      data-rows={detail === "rows" || undefined}
      data-join={table.joins !== null || undefined}
      data-shared={table.shared || undefined}
      style={style as CSSProperties}
    >
      {detail === "name" && <div className="schema-card-name">{breakableName(name)}</div>}
      {detail === "rows" && (
        <>
          <div className="schema-card-head font-mono text-[13px] font-semibold">
            <span className="truncate" title={name}>
              {name}
            </span>
            {table.joins && (
              <span className="ml-auto shrink-0 rounded-[4px] bg-ink px-1.5 text-[11px] leading-[18px] text-link">
                n-n
              </span>
            )}
          </div>
          <div className="pt-0.5 font-mono text-xs leading-5 whitespace-nowrap">
            {shownColumns(table, allColumns).map((column) => {
              const reference = columnReference(table, column.name, schema);
              const lines = marks?.get(column.name);
              return (
                <div
                  key={column.name}
                  className="schema-row"
                  data-lit={lines !== undefined || undefined}
                  style={lines?.length === 1 ? lineColour(lines[0]!) : undefined}
                >
                  <ColumnIcon column={column} reference={reference} />
                  <span className="truncate">{column.name}</span>
                  {lines && <LineMarks colours={lines} />}
                  <span
                    className={cn(
                      "ml-auto min-w-0 shrink-[1000] truncate",
                      reference === null ? columnTone(column.type) : "text-link",
                    )}
                  >
                    {reference === null ? column.type : `→ ${reference}`}
                    {column.nullable && reference === null && " null"}
                  </span>
                </div>
              );
            })}
            {more && <div className="h-5 pr-3 pl-8 text-muted">{more}</div>}
          </div>
        </>
      )}
    </div>
  );
});

function LineMarks({ colours }: { colours: number[] }) {
  const rest = colours.length - MOST_MARKS;
  return (
    <span className="schema-marks">
      {colours.slice(0, MOST_MARKS).map((colour, i) => (
        <span key={i} className="schema-mark" style={lineColour(colour)} />
      ))}
      {rest > 0 && <span className="pl-0.5 text-[11px] leading-[13px] text-muted">+{rest}</span>}
    </span>
  );
}
