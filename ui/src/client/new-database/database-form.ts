import { type DatabaseDraft, type DatabaseOptions, System } from "@/client/api/generated/model";

export type DatabaseForm = {
  name: string;
  owner: string;
  template: string;
  encoding: string;
  collation: string;
  ctype: string;
};
type Locale = { encoding: string; collation: string; ctype: string };

export const EMPTY_FORM: DatabaseForm = { name: "", owner: "", template: "", encoding: "", collation: "", ctype: "" };
export const BARE_TEMPLATE = "template0";
const PLAIN_LOCALE = "C";

export const changesLocale = ({ encoding, collation, ctype }: DatabaseForm) => `${encoding}${collation}${ctype}` !== "";

export const copiesLocale = ({ template }: DatabaseForm) => template !== "" && template !== BARE_TEMPLATE;

export function toDraft(form: DatabaseForm, system: System): DatabaseDraft {
  const { name, owner, template, encoding, collation, ctype } = form;
  return {
    name,
    owner: owner || null,
    template: template || null,
    encoding: encoding || null,
    collation: collation || null,
    ctype: system === System.postgresql ? ctype || collation || null : null,
  };
}

export function templateOf(form: DatabaseForm, { defaultTemplate }: DatabaseOptions): string {
  return form.template || (changesLocale(form) ? BARE_TEMPLATE : (defaultTemplate ?? ""));
}

export function defaultLocale(form: DatabaseForm, options: DatabaseOptions): Locale {
  const template = options.templates.find(({ name }) => name === templateOf(form, options));
  if (template) return template;
  const encoding = options.encodings.find(({ name }) => name === form.encoding);
  const collation = encoding?.defaultCollation ?? options.defaultCollation;
  return { encoding: options.defaultEncoding, collation, ctype: collation };
}

export function collationsFor(form: DatabaseForm, options: DatabaseOptions): string[] {
  const wanted = form.encoding || defaultLocale(form, options).encoding;
  const usable = options.collations.filter(({ encoding }) => encoding === null || encoding === wanted);
  return [...new Set(usable.map(({ name }) => name))];
}

export function chooseTemplate(form: DatabaseForm, template: string): DatabaseForm {
  const next = { ...form, template };
  return copiesLocale(next) ? { ...next, encoding: "", collation: "", ctype: "" } : next;
}

export function chooseEncoding(form: DatabaseForm, encoding: string, options: DatabaseOptions): DatabaseForm {
  const next = { ...form, encoding };
  const usable = collationsFor(next, options);
  if (options.templates.length === 0)
    return { ...next, collation: usable.includes(form.collation) ? form.collation : "" };

  const locale = defaultLocale(next, options);
  const isUsable = (name: string, standard: string) =>
    usable.includes(name || standard) || (name === "" && (encoding || locale.encoding) === locale.encoding);
  const fallback = usable.includes(PLAIN_LOCALE) ? PLAIN_LOCALE : (usable[0] ?? "");
  return {
    ...next,
    collation: isUsable(form.collation, locale.collation) ? form.collation : fallback,
    ctype: isUsable(form.ctype, form.collation || locale.ctype) ? form.ctype : "",
  };
}
