import { useMutation, useQueryClient } from "@tanstack/react-query";
import { differenceOf, type Difference } from "@/client/alter/difference";
import { applyTableChange, previewTableChange } from "@/client/api/generated/alter/alter";
import { getListSchemasQueryKey } from "@/client/api/generated/browse/browse";
import type { Structure, TableChangePreview, TableDraft } from "@/client/api/generated/model";
import { getTableStructure } from "@/client/api/generated/schema/schema";
import { errorCodeOf } from "@/client/api/error-code";
import { queriesUnder } from "@/client/api/query-url";
import type { ApiError } from "@/client/api/request";

export type OpenedTable = { name: string; structure: Structure };
export type Conflict = { kind: "conflict"; latest: Structure; difference: Difference | null };
export type Review = TableChangePreview & { kind: "review"; draft: TableDraft };

type SchemaAddress = { connectionId: string; database: string; schema: string };

export function useTableChange({ connectionId, database, schema }: SchemaAddress, opened?: OpenedTable) {
  const queryClient = useQueryClient();
  const table = opened?.name ?? null;

  const readConflict = async ({ name, structure }: OpenedTable): Promise<Conflict> => {
    const latest = await getTableStructure(connectionId, database, schema, name);
    return { kind: "conflict", latest, difference: differenceOf(structure, latest) };
  };
  const findConflict = async () => {
    const conflict = opened && (await readConflict(opened));
    return conflict?.difference ? conflict : undefined;
  };
  const conflictOf = (failure: unknown) => {
    if (!opened || errorCodeOf(failure as ApiError) !== "TABLE.CHANGED") throw failure;
    return readConflict(opened);
  };

  const preview = useMutation<Review | Conflict, ApiError, TableDraft>({
    mutationFn: async (draft) => {
      try {
        const before = await findConflict();
        if (before) return before;
        const result = await previewTableChange(connectionId, database, schema, { table, draft });
        return (await findConflict()) ?? { kind: "review", draft, ...result };
      } catch (failure) {
        return conflictOf(failure);
      }
    },
  });

  const apply = useMutation<Conflict | undefined, ApiError, Review>({
    mutationFn: async ({ draft, statements }) => {
      try {
        await applyTableChange(connectionId, database, schema, { table, draft, expectedStatements: statements });
      } catch (failure) {
        return conflictOf(failure);
      }
      const [schemas] = getListSchemasQueryKey(connectionId, database);
      void queryClient.invalidateQueries(queriesUnder(schemas));
    },
  });

  return { preview, apply };
}
