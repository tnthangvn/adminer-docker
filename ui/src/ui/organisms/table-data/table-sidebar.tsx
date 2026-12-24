import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useMemo, useState, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { NavLink, useNavigate } from "react-router";
import { useListTables } from "@/client/api/generated/browse/browse";
import { tablePath, type TableAddress } from "@/client/paths";
import { matchesName, sortTables } from "@/client/table-list";
import { Input } from "@/ui/primitives/input";

const ROW_HEIGHT = 24;

export function TableSidebar(address: TableAddress) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [filter, setFilter] = useState("");
  const [scroller, setScroller] = useState<HTMLDivElement | null>(null);
  const { data } = useListTables(address.connectionId, address.database, address.schema);
  const tables = useMemo(() => sortTables(data ?? [], { key: "name", descending: false }), [data]);
  const shown = tables.filter(({ name }) => matchesName(name, filter));
  const current = shown.findIndex(({ name }) => name === address.table);
  const virtualizer = useVirtualizer({
    count: shown.length,
    getScrollElement: () => scroller,
    estimateSize: () => ROW_HEIGHT,
    overscan: 10,
  });

  useEffect(() => {
    if (scroller && current >= 0) virtualizer.scrollToIndex(current);
  }, [virtualizer, scroller, current]);

  const open = (event: SubmitEvent) => {
    event.preventDefault();
    if (shown[0]) void navigate(tablePath({ ...address, table: shown[0].name }));
  };

  return (
    <aside
      aria-label={t("browse.tables.title")}
      className="flex w-[264px] shrink-0 flex-col border-r border-edge bg-panel max-desktop:hidden"
    >
      <form onSubmit={open} className="border-b border-edge px-4 py-3">
        <label className="flex flex-col gap-1.5 text-xs text-muted">
          {t("data.findTable")}
          <Input
            type="search"
            placeholder={t("data.findTableHint")}
            value={filter}
            onChange={(event) => setFilter(event.target.value)}
          />
        </label>
      </form>
      <div ref={setScroller} className="min-h-0 flex-1 overflow-auto">
        <ul className="relative my-1.5" style={{ height: virtualizer.getTotalSize() }}>
          {virtualizer.getVirtualItems().map(({ index, start }) => {
            const name = shown[index]?.name ?? "";
            return (
              <li key={name} className="absolute inset-x-0" style={{ top: start }}>
                <NavLink
                  to={tablePath({ ...address, table: name })}
                  title={name}
                  className="block h-6 truncate px-4 font-mono text-xs leading-6 text-muted -outline-offset-2! hover:bg-raise hover:text-fg aria-[current=page]:bg-sel aria-[current=page]:text-here"
                >
                  {name}
                </NavLink>
              </li>
            );
          })}
        </ul>
      </div>
    </aside>
  );
}
