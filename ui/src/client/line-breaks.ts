const LINE_BREAK = /\r\n|\r|\n/g;

const kindsIn = (text: string) => new Set(text.match(LINE_BREAK));

export const hasMixedLineBreaks = (text: string) => kindsIn(text).size > 1;

export function keepLineBreaks(original: string | null | undefined, typed: string): string {
  const [kind, other] = kindsIn(original ?? "");
  return kind && !other ? typed.replace(LINE_BREAK, () => kind) : typed;
}
