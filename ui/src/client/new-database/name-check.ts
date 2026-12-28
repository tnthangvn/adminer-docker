import { type DatabaseOptions, System } from "@/client/api/generated/model";

export type NameProblem =
  | { kind: "required" | "taken" | "endSpace" | "unsupported" }
  | { kind: "bytes" | "characters"; length: number; limit: number };

const MAX_BYTES = 63;
const MAX_CHARACTERS = 64;
const PLAIN_NAME = {
  [System.postgresql]: /^[a-z_][a-z0-9_$]*$/,
  [System.mysql]: /^(?!\d+$)[a-zA-Z0-9_$]+$/,
};
const RESERVED = new Set(
  `add all alter analyze and any array as asc before between both by call cascade case cast change check collate column
  condition constraint continue convert create cross cube current_date current_time current_timestamp current_user cursor
  database databases default deferrable delayed delete desc describe distinct div do drop dual each else end except
  exists exit explain false fetch for force foreign from fulltext function grant group groups having if ignore in index
  initially inner insert intersect interval into is join key keys kill lateral leading left like limit lines load lock
  loop match mod natural not null offset on only option or order out outer over partition placing primary procedure
  range rank read references regexp release rename repeat replace require restrict return returning revoke right row
  rows schema schemas select session_user set show similar some sql starting symmetric system table then to trailing
  trigger true undo union unique unlock unsigned update usage use user using values variadic verbose when where while
  window with write xor zerofill`.split(/\s+/),
);

export function findNameProblem(
  name: string,
  system: System,
  options?: Pick<DatabaseOptions, "names" | "ignoresCase">,
): NameProblem | undefined {
  if (name.trim() === "") return { kind: "required" };
  if (system === System.postgresql) {
    const { length } = new TextEncoder().encode(name);
    if (length > MAX_BYTES) return { kind: "bytes", length, limit: MAX_BYTES };
  } else {
    const characters = [...name];
    if (characters.some((character) => character.length > 1)) return { kind: "unsupported" };
    if (characters.length > MAX_CHARACTERS) {
      return { kind: "characters", length: characters.length, limit: MAX_CHARACTERS };
    }
    if (name.endsWith(" ")) return { kind: "endSpace" };
  }
  const spelling = (text: string) => (options?.ignoresCase ? text.toLowerCase() : text);
  return options?.names.some((known) => spelling(known) === spelling(name)) ? { kind: "taken" } : undefined;
}

export function quotedName(name: string, system: System): string | undefined {
  const isMysql = system === System.mysql;
  const plain = PLAIN_NAME[isMysql ? System.mysql : System.postgresql];
  if (plain.test(name) && !RESERVED.has(name.toLowerCase())) return undefined;
  return isMysql ? `\`${name.replaceAll("`", "``")}\`` : `"${name.replaceAll('"', '""')}"`;
}
