import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useGetRow } from "@/client/api/generated/browse/browse";
import type { Cell, Column, RowKey, TableColumns } from "@/client/api/generated/model";
import type { TableAddress } from "@/client/paths";
import { draftOfRow, type RowDraft } from "@/client/table-data/row-draft";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { RowDetails } from "@/ui/organisms/table-data/row-details";
import { RowForm, type RowSubmit } from "@/ui/organisms/table-data/row-form";
import { Button } from "@/ui/primitives/button";
import { Skeleton } from "@/ui/primitives/skeleton";

type RowPanelProps = {
  address: TableAddress;
  info: TableColumns;
  rowKey?: RowKey;
  cells?: (Cell | null)[];
  canInsert: boolean;
  hrefOf: (column: Column) => ((text: string) => string) | undefined;
  onSave: (row: RowSubmit) => Promise<unknown>;
  onReadLatest: () => Promise<(Cell | null)[]>;
  onDirtyChange: (isDirty: boolean) => void;
  onLeaveEdit: (action: () => void) => void;
  onClone: (copied: RowDraft) => void;
  onDelete: () => void;
};

export function RowPanel(props: RowPanelProps) {
  const { address, info, rowKey, canInsert, hrefOf, onSave, onReadLatest, onDirtyChange, onLeaveEdit } = props;
  const { connectionId, database, schema, table } = address;
  const { columns } = info;
  const { t } = useTranslation();
  const [isEditing, setIsEditing] = useState(false);
  const { data, error } = useGetRow(
    connectionId,
    database,
    schema,
    table,
    { key: rowKey ?? {} },
    { query: { enabled: rowKey !== undefined, refetchOnWindowFocus: false } },
  );
  const cells = data?.cells ?? props.cells;
  const isWhole = data !== undefined || (cells !== undefined && cells.every((cell) => !cell?.truncated));

  if (error) {
    return (
      <div className="p-4">
        <MutationError error={error} />
      </div>
    );
  }
  if (!cells) {
    return (
      <div role="status" aria-label={t("app.loading")} className="flex flex-col gap-5 p-4">
        {Array.from({ length: 6 }, (_, index) => (
          <Skeleton key={index} />
        ))}
      </div>
    );
  }

  if (isEditing && data) {
    return (
      <RowForm
        columns={columns}
        base={draftOfRow(columns, data.cells)}
        submitLabel={t("data.save")}
        onReadLatest={onReadLatest}
        onDirtyChange={onDirtyChange}
        onSubmit={async (row) => {
          await onSave(row);
          setIsEditing(false);
        }}
        onCancel={() => onLeaveEdit(() => setIsEditing(false))}
      />
    );
  }

  return (
    <>
      <RowDetails columns={columns} cells={cells} hrefOf={hrefOf} />
      <div className="flex shrink-0 flex-wrap items-center gap-2 border-t border-edge px-4 py-2.5">
        {rowKey ? (
          <Button variant="primary" disabled={!data} onClick={() => setIsEditing(true)}>
            {t("data.editRow")}
          </Button>
        ) : (
          <p className="w-full text-xs text-muted">{t("data.noKey")}</p>
        )}
        {canInsert && (
          <Button disabled={!isWhole} onClick={() => props.onClone(draftOfRow(columns, cells))}>
            {t("data.clone")}
          </Button>
        )}
        {rowKey && (
          <Button className="ml-auto text-bin" onClick={props.onDelete}>
            {t("data.delete")}
          </Button>
        )}
      </div>
    </>
  );
}
