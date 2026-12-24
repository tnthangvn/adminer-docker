import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMoveTables } from "@/client/api/generated/alter/alter";
import { getListSchemasQueryKey, useListSchemas } from "@/client/api/generated/browse/browse";
import { queriesUnder } from "@/client/api/query-url";
import type { SchemaAddress } from "@/client/paths";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";
import { Field } from "@/ui/molecules/field";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { Select } from "@/ui/primitives/select";

type MoveTablesProps = {
  address: SchemaAddress;
  names: string[];
  onMoved: (schema: string) => void;
  onCancel: () => void;
};

export function MoveTables({ address, names, onMoved, onCancel }: MoveTablesProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [toSchema, setToSchema] = useState("");
  const { connectionId, database, schema } = address;
  const schemas = useListSchemas(connectionId, database);
  const move = useMoveTables({
    mutation: {
      onSuccess: () => {
        const [url] = getListSchemasQueryKey(connectionId, database);
        void queryClient.invalidateQueries(queriesUnder(url));
        onMoved(toSchema);
      },
    },
  });
  const error = move.error ?? schemas.error;

  return (
    <ConfirmDialog
      title={t("alter.move.title", { count: names.length, name: names[0] ?? "" })}
      description={t("alter.move.text")}
      action={t("alter.move.confirm")}
      cancel={t("alter.cancel")}
      isPending={move.isPending}
      error={error && <MutationError error={error} />}
      onConfirm={() => toSchema && move.mutate({ connectionId, database, schema, data: { tables: names, toSchema } })}
      onCancel={onCancel}
    >
      <Field label={t("alter.move.schema")}>
        {(control) => (
          <Select {...control} required value={toSchema} onChange={(event) => setToSchema(event.target.value)}>
            <option value="">{t("alter.move.choose")}</option>
            {schemas.data
              ?.filter(({ name }) => name !== schema)
              .map(({ name }) => (
                <option key={name}>{name}</option>
              ))}
          </Select>
        )}
      </Field>
    </ConfirmDialog>
  );
}
