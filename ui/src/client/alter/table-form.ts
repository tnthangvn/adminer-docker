import type { DefaultDraft, IndexDraft, Structure, TableDraft } from "@/client/api/generated/model";

type Part = { id: string; originalName: string | null; isRemoved: boolean; name: string };

export type ColumnForm = Part & {
  type: string;
  nullable: boolean;
  defaultKind: DefaultDraft["kind"];
  defaultText: string;
  identity: boolean;
  comment: string;
  isComputed: boolean;
};
export type IndexKind = "primary" | "unique" | "plain";
export type IndexForm = Part & { kind: IndexKind; columns: string[]; definition: string };
export type ColumnPair = { column: string; referenced: string };
export type ForeignKeyForm = Part & {
  isSelf: boolean;
  referencedSchema: string;
  referencedTable: string;
  pairs: ColumnPair[];
  onUpdate: string;
  onDelete: string;
};
export type TableForm = {
  originalName: string | null;
  name: string;
  comment: string;
  columns: ColumnForm[];
  indexes: IndexForm[];
  foreignKeys: ForeignKeyForm[];
  nextId: number;
};

export type PartList = "columns" | "indexes" | "foreignKeys";
export type FormAction =
  | { type: "table"; values: Partial<Pick<TableForm, "name" | "comment">> }
  | { type: "add"; list: PartList; schema: string }
  | { type: "change"; list: PartList; id: string; values: Partial<ColumnForm & IndexForm & ForeignKeyForm> }
  | { type: "remove" | "restore"; list: PartList; id: string };

export const NO_ACTION = "NO ACTION";

const kept = (name: string) => ({ id: `kept:${name}`, originalName: name, isRemoved: false, name });
const idOf = (names: readonly { name: string }[], name: string) =>
  names.some((other) => other.name === name) ? kept(name).id : name;

export function formOf(table: string, schema: string, structure: Structure): TableForm {
  const { columns } = structure;
  return {
    originalName: table,
    name: table,
    comment: structure.comment ?? "",
    columns: columns.map((column) => ({
      ...kept(column.name),
      type: column.type,
      nullable: column.nullable,
      defaultKind: column.default == null ? "none" : "expression",
      defaultText: column.default ?? "",
      identity: Boolean(column.identity),
      comment: column.comment ?? "",
      isComputed: column.generated && !column.identity,
    })),
    indexes: structure.indexes.map((index) => ({
      ...kept(index.name),
      kind: index.primary ? "primary" : index.unique ? "unique" : "plain",
      columns: index.columns.map((name) => idOf(columns, name)),
      definition: index.definition,
    })),
    foreignKeys: structure.foreignKeys.map((key) => {
      const isSelf = key.referencedSchema === schema && key.referencedTable === table;
      return {
        ...kept(key.name),
        isSelf,
        referencedSchema: key.referencedSchema,
        referencedTable: key.referencedTable,
        pairs: key.columns.map((name, index) => {
          const referenced = key.referencedColumns[index] ?? "";
          return { column: idOf(columns, name), referenced: isSelf ? idOf(columns, referenced) : referenced };
        }),
        onUpdate: key.onUpdate,
        onDelete: key.onDelete,
      };
    }),
    nextId: 1,
  };
}

export const newForm = (schema: string): TableForm =>
  changeForm(
    { originalName: null, name: "", comment: "", columns: [], indexes: [], foreignKeys: [], nextId: 1 },
    { type: "add", list: "columns", schema },
  );

function newPart(form: TableForm, list: PartList, schema: string) {
  const part = { id: `new:${form.nextId}`, originalName: null, isRemoved: false, name: "" };
  switch (list) {
    case "columns":
      return {
        ...part,
        type: "",
        nullable: true,
        defaultKind: "none",
        defaultText: "",
        identity: false,
        comment: "",
        isComputed: false,
      } satisfies ColumnForm;
    case "indexes": {
      const isFirst = form.originalName === null && form.indexes.length === 0;
      return { ...part, kind: isFirst ? "primary" : "plain", columns: [], definition: "" } satisfies IndexForm;
    }
    case "foreignKeys":
      return {
        ...part,
        isSelf: false,
        referencedSchema: schema,
        referencedTable: "",
        pairs: [{ column: "", referenced: "" }],
        onUpdate: NO_ACTION,
        onDelete: NO_ACTION,
      } satisfies ForeignKeyForm;
  }
}

export function changeForm(form: TableForm, action: FormAction): TableForm {
  if (action.type === "table") return { ...form, ...action.values };
  const { list } = action;
  const parts: Part[] = form[list];
  if (action.type === "add") {
    return { ...form, [list]: [...parts, newPart(form, list, action.schema)], nextId: form.nextId + 1 };
  }
  const isTarget = ({ id }: Part) => id === action.id;
  if (action.type === "remove" && parts.some((part) => isTarget(part) && part.originalName === null)) {
    return { ...form, [list]: parts.filter((part) => !isTarget(part)) };
  }
  const values = action.type === "change" ? action.values : { isRemoved: action.type === "remove" };
  return { ...form, [list]: parts.map((part) => (isTarget(part) ? { ...part, ...values } : part)) };
}

export const wantedName = ({ name, originalName }: { name: string; originalName: string | null }) =>
  name === originalName ? name : name.trim();

export function draftOf(form: TableForm, schema: string): TableDraft {
  const names = new Map(form.columns.map((column) => [column.id, wantedName(column)]));
  const nameOf = (id: string) => names.get(id) ?? id;
  const present = <Item extends Part>(parts: Item[]) => parts.filter(({ isRemoved }) => !isRemoved);
  const table = wantedName(form);
  return {
    name: table,
    comment: form.comment || null,
    columns: present(form.columns).map((column) => ({
      originalName: column.originalName,
      name: wantedName(column),
      type: column.type.trim(),
      nullable: column.nullable,
      default: defaultOf(column),
      identity: column.identity,
      comment: column.comment || null,
    })),
    indexes: present(form.indexes).map((index): IndexDraft => ({
      originalName: index.originalName,
      name: wantedName(index) || null,
      columns: index.columns.map(nameOf),
      unique: index.kind !== "plain",
      primary: index.kind === "primary",
    })),
    foreignKeys: present(form.foreignKeys).map((key) => ({
      originalName: key.originalName,
      name: wantedName(key) || null,
      columns: key.pairs.map(({ column }) => nameOf(column)),
      referencedSchema: key.isSelf ? schema : key.referencedSchema,
      referencedTable: key.isSelf ? table : key.referencedTable,
      referencedColumns: key.pairs.map(({ referenced }) => (key.isSelf ? nameOf(referenced) : referenced)),
      onUpdate: key.onUpdate,
      onDelete: key.onDelete,
    })),
  };
}

function defaultOf({ defaultKind, defaultText }: ColumnForm): DefaultDraft {
  if (defaultKind === "value") return { kind: "value", text: defaultText };
  if (defaultKind === "expression") return { kind: "expression", sql: defaultText.trim() };
  return { kind: "none" };
}
