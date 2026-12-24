import { useMemo } from "react";
import { useLocation, useNavigate } from "react-router";
import { readTableView, writeTableView, type TableView } from "@/client/table-data/table-view";

export function useTableView() {
  const { search } = useLocation();
  const navigate = useNavigate();
  const view = useMemo(() => readTableView(new URLSearchParams(search)), [search]);
  const change = (changes: Partial<TableView>) =>
    void navigate({ search: writeTableView({ ...view, page: 1, ...changes }) });
  return { view, change };
}
