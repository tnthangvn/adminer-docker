import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useGetRow } from "@/client/api/generated/browse/browse";
import type { Cell, Column, RowKey, System, TableColumns } from "@/client/api/generated/model";
import type { ApiError } from "@/client/api/request";
import { shownRow } from "@/client/hooks/use-row-changes";
import type { TableAddress } from "@/client/paths";
import { draftOfRow, type RowDraft } from "@/client/table-data/row-draft";
import { BinaryFile } from "@/ui/organisms/table-data/binary-file";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { RelatedRows } from "@/ui/organisms/table-data/related-rows";
import { RowDetails } from "@/ui/organisms/table-data/row-details";
import { RowForm, type RowSubmit } from "@/ui/organisms/table-data/row-form";
import { Button } from "@/ui/primitives/button";
import { Skeleton } from "@/ui/primitives/skeleton";

type RowPanelProps = {
  address: TableAddress;
  info: TableColumns;
  system: System;
  hasRelated: boolean;
  rowKey?: RowKey;
  cells?: (Cell | null)[];
  canInsert: boolean;
  hrefOf: (column: Column) => ((text: string) => string) | undefined;
  onSave: (row: RowSubmit) => Promise<unknown>;
  onReadLatest: () => Promise<(Cell | null)[]>;
  onDirtyChange: (isDirty: boolean) => void;
  onLeaveEdit: (action: () => void) => void;
  onFileSaved: (columnName: string) => void;
  onClone: (copied: RowDraft) => void;
  onReadWhole: () => Promise<(Cell | null)[]>;
  onDelete: () => void;
};

export function RowPanel(props: RowPanelProps) {
  const { address, info, system, hasRelated, rowKey, canInsert, hrefOf } = props;
  const { onSave, onReadLatest, onDirtyChange, onLeaveEdit } = props;
  const { connectionId, database, schema, table } = address;
  const { columns } = info;
  const { t } = useTranslation();
  const [isEditing, setIsEditing] = useState(false);
  const { data, error } = useGetRow(connectionId, database, schema, table, shownRow(rowKey ?? {}), {
    query: { enabled: rowKey !== undefined, refetchOnWindowFocus: false },
  });
  const cloning = useMutation<(Cell | null)[], ApiError>({
    mutationFn: props.onReadWhole,
    onSuccess: (whole) => props.onClone(draftOfRow(columns, whole)),
  });
  const cells = data?.cells ?? props.cells;
  const cut = new Set(columns.flatMap(({ name }, index) => (data?.cells[index]?.truncated ? name : [])));
  const isWhole = data !== undefined || (cells !== undefined && cells.every((cell) => !cell?.truncated));

  if (isEditing && data) {
    return (
      <RowForm
        columns={columns}
        system={system}
        cut={cut}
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

  return (
    <>
      <RowDetails
        columns={columns}
        cells={cells}
        hrefOf={hrefOf}
        below={(column, cell) =>
          column.kind === "binary" &&
          rowKey && (
            <div className="py-1.5">
              <BinaryFile
                address={address}
                system={system}
                columnName={column.name}
                rowKey={rowKey}
                isNull={cell === null}
                canReplace={!columns.some(({ name, generated }) => name === column.name && generated)}
                onSaved={() => props.onFileSaved(column.name)}
                onDirtyChange={onDirtyChange}
              />
            </div>
          )
        }
      >
        {hasRelated && (
          <RelatedRows
            address={address}
            cellOf={(name) => cells[columns.findIndex((column) => column.name === name)]}
          />
        )}
      </RowDetails>
      <div className="flex shrink-0 flex-wrap items-center gap-2 border-t border-edge px-4 py-2.5">
        {cloning.error && (
          <div className="w-full">
            <MutationError error={cloning.error} />
          </div>
        )}
        {rowKey ? (
          <Button variant="primary" disabled={!data} onClick={() => onLeaveEdit(() => setIsEditing(true))}>
            {t("data.editRow")}
          </Button>
        ) : (
          <p className="w-full text-xs text-muted">{t("data.noKey")}</p>
        )}
        {canInsert && (
          <Button
            disabled={!isWhole || cloning.isPending}
            onClick={() => (cut.size > 0 ? cloning.mutate() : props.onClone(draftOfRow(columns, cells)))}
          >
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
