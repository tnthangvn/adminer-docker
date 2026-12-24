const APPLIED = /\n?(\d+) of (\d+) statements had already run and cannot be undone$/;

export function appliedStatements(message: string | null | undefined) {
  const match = APPLIED.exec(message ?? "");
  if (!match) return undefined;
  return { applied: match[1]!, total: match[2]!, message: message!.slice(0, match.index) };
}
