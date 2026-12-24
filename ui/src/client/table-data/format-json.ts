const TOKENS = /"(?:[^"\\]+|\\.)*"|[{}[\],:]|[^\s{}[\],:"]+/g;

export function isJson(text: string): boolean {
  try {
    JSON.parse(text);
    return true;
  } catch {
    return false;
  }
}

export function formatJson(text: string): string {
  if (!isJson(text)) return text;
  const tokens = text.match(TOKENS) ?? [];
  let depth = 0;
  let formatted = "";
  const breakLine = () => {
    formatted += `\n${"  ".repeat(depth)}`;
  };
  tokens.forEach((token, index) => {
    if (token === "{" || token === "[") {
      formatted += token;
      depth += 1;
      if (!/^[}\]]$/.test(tokens[index + 1] ?? "")) breakLine();
    } else if (token === "}" || token === "]") {
      depth -= 1;
      if (!/^[{[]$/.test(tokens[index - 1] ?? "")) breakLine();
      formatted += token;
    } else if (token === ",") {
      formatted += token;
      breakLine();
    } else {
      formatted += token === ":" ? ": " : token;
    }
  });
  return formatted;
}
