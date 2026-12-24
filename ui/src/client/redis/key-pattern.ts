export const patternOf = (text: string) => {
  if (text === "" || /[*?[]/.test(text)) return text;
  return `*${text.replaceAll("\\", "\\\\")}*`;
};
