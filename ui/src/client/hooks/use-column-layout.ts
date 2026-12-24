import { useState } from "react";
import { readColumnLayout, writeColumnLayout, type ColumnLayout } from "@/client/table-data/column-layout";

export function useColumnLayout(table: string) {
  const [layout, setLayout] = useState(() => readColumnLayout(table));
  const change = (changes: Partial<ColumnLayout>) => {
    const next = { ...layout, ...changes };
    setLayout(next);
    writeColumnLayout(table, next);
  };
  return { layout, change };
}
