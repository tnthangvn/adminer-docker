import { useVirtualizer } from "@tanstack/react-virtual";
import type { TFunction } from "i18next";
import type { Table } from "@/client/api/generated/model";
import type { Locale } from "@/client/i18n";
import type { ListedGroups } from "@/client/table-groups";
import { TableListRow } from "@/ui/organisms/table-list-row";

const estimateRowHeight = () => {
  if (matchMedia("(width < 700px)").matches) return 60;
  return matchMedia("(width < 1100px)").matches ? 44 : 32;
};

type TableListRowsProps = {
  tables: Table[];
  largestBytes: number;
  locale: Locale;
  t: TFunction;
  selected: ReadonlySet<string>;
  groupOf?: ListedGroups["groupOf"];
  pathOf: (table: string) => string;
  onSelect: (table: string) => void;
  scrollElement: HTMLDivElement | null;
};

export function TableListRows({ tables, selected, groupOf, pathOf, scrollElement, ...rowProps }: TableListRowsProps) {
  const virtualizer = useVirtualizer({
    count: tables.length,
    getScrollElement: () => scrollElement,
    estimateSize: estimateRowHeight,
    getItemKey: (index) => tables[index]?.name ?? index,
    overscan: 12,
  });
  const rows = virtualizer.getVirtualItems();
  const before = rows[0]?.start ?? 0;
  const after = virtualizer.getTotalSize() - (rows.at(-1)?.end ?? 0);

  return (
    <>
      <Spacer height={before} />
      {rows.map(({ index, key }) => {
        const table = tables[index];
        return (
          table && (
            <TableListRow
              key={key}
              ref={virtualizer.measureElement}
              index={index}
              table={table}
              path={pathOf(table.name)}
              isSelected={selected.has(table.name)}
              group={groupOf?.get(table.name)}
              {...rowProps}
            />
          )
        );
      })}
      <Spacer height={after} />
    </>
  );
}

function Spacer({ height }: { height: number }) {
  if (height <= 0) return null;
  return (
    <tr aria-hidden className="max-tablet:block" style={{ height }}>
      <td colSpan={7} className="p-0" />
    </tr>
  );
}
