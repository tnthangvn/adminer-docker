import { System } from "@/client/api/generated/model";
import { wantedName, type TableForm } from "@/client/alter/table-form";

export type FormProblem =
  | "nameRequired"
  | "nameTaken"
  | "nameTooLong"
  | "typeRequired"
  | "defaultRequired"
  | "identityNeedsIndex"
  | "identityNeedsOwnKey"
  | "columnsRequired"
  | "columnRemoved"
  | "tableRequired";
export type FormProblems = Record<string, FormProblem>;

const MAX_NAME_BYTES = 63;
const MAX_NAME_CHARACTERS = 64;

export function isTooLong(name: string, system: System | undefined): boolean {
  if (system === System.postgresql) return new TextEncoder().encode(name).length > MAX_NAME_BYTES;
  return system === System.mysql && [...name].length > MAX_NAME_CHARACTERS;
}

function identityProblem({ indexes }: TableForm, id: string, system: System | undefined): FormProblem | undefined {
  const using = indexes.filter(({ isRemoved, columns }) => !isRemoved && columns.includes(id));
  if (system === System.mysql && using.length === 0) return "identityNeedsIndex";
  const isOwnKey = using.some(({ kind, columns }) => kind === "primary" && columns.length === 1);
  return system === System.sqlite && !isOwnKey ? "identityNeedsOwnKey" : undefined;
}

export function problemsOf(form: TableForm, system: System | undefined): FormProblems {
  const problems: FormProblems = {};
  const checkName = (key: string, part: { name: string; originalName: string | null }, isRequired: boolean) => {
    const name = wantedName(part);
    if (isRequired && !name) problems[key] = "nameRequired";
    else if (name !== part.originalName && isTooLong(name, system)) problems[key] = "nameTooLong";
  };
  const removed = new Set(form.columns.filter(({ isRemoved }) => isRemoved).map(({ id }) => id));

  checkName("table.name", form, true);

  const taken = new Set<string>();
  for (const column of form.columns) {
    if (column.isRemoved) continue;
    const name = wantedName(column);
    checkName(`${column.id}.name`, column, true);
    if (name && taken.has(name)) problems[`${column.id}.name`] = "nameTaken";
    taken.add(name);
    if (!column.type.trim()) problems[`${column.id}.type`] = "typeRequired";
    if (column.defaultKind === "expression" && !column.defaultText.trim()) {
      problems[`${column.id}.default`] = "defaultRequired";
    }
    const identity = column.identity && identityProblem(form, column.id, system);
    if (identity) problems[`${column.id}.identity`] = identity;
  }

  for (const index of form.indexes) {
    if (index.isRemoved) continue;
    checkName(`${index.id}.name`, index, false);
    if (index.columns.length === 0) problems[`${index.id}.columns`] = "columnsRequired";
    if (index.columns.some((id) => removed.has(id))) problems[`${index.id}.columns`] = "columnRemoved";
  }

  for (const key of form.foreignKeys) {
    if (key.isRemoved) continue;
    checkName(`${key.id}.name`, key, false);
    if (!key.isSelf && !key.referencedTable) problems[`${key.id}.table`] = "tableRequired";
    const used = key.pairs.flatMap(({ column, referenced }) => [column, referenced]);
    if (used.length === 0 || used.includes("")) problems[`${key.id}.columns`] = "columnsRequired";
    const own = key.pairs.flatMap(({ column, referenced }) => (key.isSelf ? [column, referenced] : [column]));
    if (own.some((id) => removed.has(id))) problems[`${key.id}.columns`] = "columnRemoved";
  }
  return problems;
}
