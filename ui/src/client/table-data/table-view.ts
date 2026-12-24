import { FilterOp, type Filter, type Sort } from "@/client/api/generated/model";

export type RowFilter = { column: string | null; op: FilterOp; value: string | null };
export type TableView = { filters: RowFilter[]; sorts: Sort[]; page: number; limit: number };

export const PAGE_SIZES = [25, 50, 100, 500, 1000];
export const FILTER_OPS = Object.values(FilterOp);
export const MAX_REGEX_LENGTH = 1000;
const DEFAULT_LIMIT = 100;
const LIST_OPS: FilterOp[] = [FilterOp.in, FilterOp.notIn];
const REGEX_OPS: FilterOp[] = [FilterOp.matches, FilterOp.notMatches];
const NEGATIVE_OPS: FilterOp[] = [FilterOp.ne, FilterOp.notContains, FilterOp.notIn, FilterOp.notMatches];

const isFilterOp = (text: string): text is FilterOp => FILTER_OPS.some((op) => op === text);
export const takesValue = (op: FilterOp) => op !== FilterOp.isNull && op !== FilterOp.isNotNull;
export const takesList = (op: FilterOp) => LIST_OPS.includes(op);
export const takesRegex = (op: FilterOp) => REGEX_OPS.includes(op);
export const isNegative = (op: FilterOp) => NEGATIVE_OPS.includes(op);
export const splitLines = (text: string) => text.split(/\r?\n/).filter((line) => line !== "");

function decode(text: string): string | undefined {
  try {
    return decodeURIComponent(text);
  } catch {
    return undefined;
  }
}

function readFilter(text: string): RowFilter[] {
  const [, op = "", name = "", value = ""] = /^([^:]*):([^:]*):?(.*)$/s.exec(text) ?? [];
  const column = decode(name);
  if (!isFilterOp(op) || column === undefined || (takesValue(op) && !value)) return [];
  return [{ column: column || null, op, value: takesValue(op) ? value : null }];
}

function writeFilter({ column, op, value }: RowFilter): string {
  const start = `${op}:${encodeURIComponent(column ?? "")}`;
  return value === null ? start : `${start}:${value}`;
}

function readSort(text: string): Sort[] {
  const [, direction, column] = /^(asc|desc):(.+)$/s.exec(text) ?? [];
  return column ? [{ column, descending: direction === "desc" }] : [];
}

export function readTableView(params: URLSearchParams): TableView {
  const page = Number(params.get("page"));
  const limit = Number(params.get("limit"));
  return {
    filters: params.getAll("filter").flatMap(readFilter),
    sorts: params.getAll("sort").flatMap(readSort),
    page: Number.isSafeInteger(page) && page > 0 ? page : 1,
    limit: PAGE_SIZES.includes(limit) ? limit : DEFAULT_LIMIT,
  };
}

export function writeTableView({ filters, sorts, page, limit }: TableView): string {
  const params = new URLSearchParams();
  for (const filter of filters) params.append("filter", writeFilter(filter));
  for (const { column, descending } of sorts) params.append("sort", `${descending ? "desc" : "asc"}:${column}`);
  if (page !== 1) params.set("page", String(page));
  if (limit !== DEFAULT_LIMIT) params.set("limit", String(limit));
  const search = params.toString();
  return search && `?${search}`;
}

export function requestFilters(filters: readonly RowFilter[]): Filter[] {
  return filters.map(({ value, ...filter }) => ({
    ...filter,
    value: takesList(filter.op)
      ? splitLines(value ?? "")
          .map((item) => `"${item.replaceAll('"', '""')}"`)
          .join(",")
      : value,
  }));
}

export function nextSorts(sorts: readonly Sort[], column: string): Sort[] {
  const current = sorts.find((sort) => sort.column === column);
  if (!current) return [{ column, descending: false }];
  return current.descending ? [] : [{ column, descending: true }];
}
