import { useCallback, useMemo, useState } from "react";

type Named = { name: string };

export function useSelection<Item extends Named>(items: Item[], shown: Item[]) {
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const chosen = useMemo(() => items.filter(({ name }) => selected.has(name)), [items, selected]);
  const chosenShown = shown.filter(({ name }) => selected.has(name)).length;

  const change = useCallback(
    (names: string[], isChosen: boolean) =>
      setSelected((current) => {
        const next = new Set(current);
        for (const name of names) {
          if (isChosen) next.add(name);
          else next.delete(name);
        }
        return next;
      }),
    [],
  );
  const toggle = useCallback(
    (name: string) =>
      setSelected((current) => {
        const next = new Set(current);
        if (!next.delete(name)) next.add(name);
        return next;
      }),
    [],
  );
  const clear = useCallback(() => setSelected(new Set()), []);

  return {
    selected,
    chosen,
    toggle,
    clear,
    drop: useCallback((names: string[]) => change(names, false), [change]),
    allShown: {
      disabled: shown.length === 0,
      checked: chosenShown > 0 && chosenShown === shown.length,
      isMixed: chosenShown > 0 && chosenShown < shown.length,
      onChange: (event: { target: { checked: boolean } }) =>
        change(
          shown.map(({ name }) => name),
          event.target.checked,
        ),
    },
  };
}
