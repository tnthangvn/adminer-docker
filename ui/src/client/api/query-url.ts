import type { Query, QueryKey } from "@tanstack/react-query";

const urlOf = ([first, second]: QueryKey) => String(first === "POST" ? second : first);

export const queriesUnder = (url: string) => ({
  predicate: ({ queryKey }: Pick<Query, "queryKey">) => urlOf(queryKey).startsWith(url),
});
