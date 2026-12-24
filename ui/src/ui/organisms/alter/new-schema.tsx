import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import { useCreateSchema } from "@/client/api/generated/alter/alter";
import { getListSchemasQueryKey } from "@/client/api/generated/browse/browse";
import { tablesPath } from "@/client/paths";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";
import { Field } from "@/ui/molecules/field";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { Input } from "@/ui/primitives/input";

type NewSchemaProps = { connectionId: string; database: string; onClose: () => void };

export function NewSchema({ connectionId, database, onClose }: NewSchemaProps) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [text, setText] = useState("");
  const [isMissing, setIsMissing] = useState(false);
  const name = text.trim();
  const create = useCreateSchema({
    mutation: {
      onSuccess: () => {
        void queryClient.invalidateQueries({ queryKey: getListSchemasQueryKey(connectionId, database), exact: true });
        onClose();
        void navigate(tablesPath(connectionId, database, name));
      },
    },
  });

  return (
    <ConfirmDialog
      title={t("alter.schemas.newTitle")}
      description={t("alter.schemas.newText")}
      action={t("alter.schemas.create")}
      cancel={t("alter.cancel")}
      isPending={create.isPending}
      error={create.error && <MutationError error={create.error} />}
      onConfirm={() => {
        setIsMissing(!name);
        if (name) create.mutate({ connectionId, database, data: { name } });
      }}
      onCancel={onClose}
    >
      <Field label={t("alter.schemas.name")} error={isMissing && !name && t("alter.problem.nameRequired")}>
        {(control) => <Input {...control} value={text} onChange={(event) => setText(event.target.value)} />}
      </Field>
    </ConfirmDialog>
  );
}
