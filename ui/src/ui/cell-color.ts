import type { ColumnKind } from "@/client/api/generated/model";

const COLORS: Partial<Record<ColumnKind, string>> = {
  number: "text-num",
  text: "text-str",
  date: "text-date",
  time: "text-date",
  timestamp: "text-date",
  binary: "text-bin",
};

export const cellColor = (kind: ColumnKind) => COLORS[kind] ?? "text-fg";
