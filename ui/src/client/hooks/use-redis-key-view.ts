import { useMemo } from "react";
import { useLocation, useNavigate } from "react-router";
import { readKeyView, writeKeyView, type KeyView } from "@/client/redis/key-view";

export function useRedisKeyView() {
  const { search } = useLocation();
  const navigate = useNavigate();
  const view = useMemo(() => readKeyView(search), [search]);
  return {
    view,
    searchOf: (changes: Partial<KeyView>) => writeKeyView({ ...view, ...changes }),
    change: (changes: Partial<KeyView>) =>
      void navigate({ search: writeKeyView({ ...readKeyView(window.location.search), ...changes }) }),
  };
}
