import type { TableForm } from "@/client/alter/table-form";
import { System, type Structure } from "@/client/api/generated/model";

export type Losses = {
  columns: string[];
  types: { name: string; from: string; to: string }[];
  indexes: string[];
  foreignKeys: string[];
  checks: string[];
};

const LETTER = String.raw`[\p{L}\p{N}_$"\x60]`;

const escaped = (text: string) => text.replace(/[\\^$.*+?()[\]{}|/]/g, "\\$&");

function mentions(sql: string, name: string, system: System): boolean {
  const isPostgres = system === System.postgresql;
  const quoted = ['"', "`"].map((quote) => escaped(quote + name.replaceAll(quote, quote + quote) + quote));
  if (new RegExp(quoted.join("|"), isPostgres ? "u" : "iu").test(sql)) return true;
  if (isPostgres && /[A-Z]/.test(name)) return false;
  return new RegExp(`(?<!${LETTER})${escaped(name)}(?!${LETTER})`, "iu").test(sql);
}

const partsOf = (definition: string) => definition.slice(definition.indexOf("("));

export function lossesOf(structure: Structure, form: TableForm, system: System): Losses {
  const removedFrom = (parts: { originalName: string | null; isRemoved: boolean }[]) =>
    parts.flatMap(({ originalName, isRemoved }) => (isRemoved && originalName !== null ? [originalName] : []));
  const columns = removedFrom(form.columns);
  const indexes = new Set(removedFrom(form.indexes));
  const usesRemoved = (sql: string) => columns.some((name) => mentions(sql, name, system));
  const types = structure.columns.flatMap(({ name, type }) => {
    const wanted = form.columns.find(({ originalName, isRemoved }) => originalName === name && !isRemoved);
    const to = wanted?.type.trim();
    return to !== undefined && to !== type ? [{ name, from: type, to }] : [];
  });
  return {
    columns,
    types,
    indexes: structure.indexes
      .filter(({ name, definition }) => indexes.has(name) || usesRemoved(partsOf(definition)))
      .map(({ name }) => name),
    foreignKeys: removedFrom(form.foreignKeys),
    checks: structure.checks.filter(({ definition }) => usesRemoved(definition)).map(({ name }) => name),
  };
}
