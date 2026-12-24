import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import { useDropSchema } from "@/client/api/generated/alter/alter";
import { getListSchemasQueryKey, useListTables } from "@/client/api/generated/browse/browse";
import { databasePath, type SchemaAddress } from "@/client/paths";
import { CheckboxField } from "@/ui/molecules/checkbox-field";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";

export function DropSchema({ address, onClose }: { address: SchemaAddress; onClose: () => void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [isCascading, setIsCascading] = useState(false);
  const { connectionId, database, schema } = address;
  const tables = useListTables(connectionId, database, schema, { query: { refetchOnMount: "always" } });
  const names = tables.isFetching ? undefined : tables.data?.map(({ name }) => name);
  const drop = useDropSchema({
    mutation: {
      onSuccess: () => {
        queryClient.removeQueries({ queryKey: getListSchemasQueryKey(connectionId, database), exact: true });
        void navigate(databasePath(connectionId, database));
      },
    },
  });
  const error = drop.error ?? tables.error;

  return (
    <ConfirmDialog
      title={t("alter.schemas.dropTitle", { name: schema })}
      description={t("alter.schemas.dropText")}
      action={t("alter.schemas.dropAction")}
      cancel={t("alter.cancel")}
      isDangerous
      isPending={drop.isPending}
      error={error && <MutationError error={error} />}
      typed={{ label: t("alter.schemas.type", { name: schema }), expected: schema }}
      onConfirm={() => names && drop.mutate({ connectionId, database, schema, params: { cascade: isCascading } })}
      onCancel={onClose}
    >
      {!names ? (
        <p role="status" className="text-xs text-muted">
          {tables.isFetching && t("alter.schemas.reading")}
        </p>
      ) : names.length === 0 ? (
        <p className="text-xs text-muted">{t("alter.schemas.empty")}</p>
      ) : (
        <div className="text-xs">
          <p className="text-bin">{t("alter.schemas.tables", { count: names.length })}</p>
          <p className="mt-1 max-h-28 overflow-auto font-mono wrap-anywhere text-muted">{names.join(", ")}</p>
        </div>
      )}
      <CheckboxField
        label={t("alter.schemas.cascade")}
        hint={t("alter.schemas.cascadeHint")}
        checked={isCascading}
        onChange={setIsCascading}
      />
    </ConfirmDialog>
  );
}
