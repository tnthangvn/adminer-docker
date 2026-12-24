import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocation, useNavigate } from "react-router";
import type { Cell, Column, Connection, RowKey, RowPage, TableColumns } from "@/client/api/generated/model";
import { formatNumber } from "@/client/format";
import { useColumnLayout } from "@/client/hooks/use-column-layout";
import { useDevice } from "@/client/hooks/use-device";
import { useErrorText } from "@/client/hooks/use-error-text";
import { useFilterCheck } from "@/client/hooks/use-filter-check";
import { useLocale } from "@/client/hooks/use-locale";
import { useRowChanges } from "@/client/hooks/use-row-changes";
import { useTableRows } from "@/client/hooks/use-table-rows";
import { useTableView } from "@/client/hooks/use-table-view";
import { useUnsavedChanges } from "@/client/hooks/use-unsaved-changes";
import { tablePath, type TableAddress } from "@/client/paths";
import { guessWidth, shownColumns } from "@/client/table-data/column-layout";
import { writeRows, type CopyFormat } from "@/client/table-data/copy-rows";
import { referencedTable } from "@/client/table-data/referenced-table";
import { draftOfNewRow, keyAfter, type RowDraft } from "@/client/table-data/row-draft";
import { nextSorts, writeTableView } from "@/client/table-data/table-view";
import type { ApiError } from "@/client/api/request";
import { writeClipboard } from "@/client/write-clipboard";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";
import { EmptyState } from "@/ui/molecules/empty-state";
import { DataGrid, type CellEvent, type GridColumn } from "@/ui/organisms/data-grid/data-grid";
import { RequestError } from "@/ui/organisms/request-error";
import { TableHeading } from "@/ui/organisms/structure/table-heading";
import { CellEditor } from "@/ui/organisms/table-data/cell-editor";
import { MutationError } from "@/ui/organisms/table-data/mutation-error";
import { RowForm, type RowSubmit } from "@/ui/organisms/table-data/row-form";
import { RowPanel } from "@/ui/organisms/table-data/row-panel";
import { RowsExport } from "@/ui/organisms/table-data/rows-export";
import { RowsFooter } from "@/ui/organisms/table-data/rows-footer";
import { SidePanel } from "@/ui/organisms/table-data/side-panel";
import { ViewBar } from "@/ui/organisms/table-data/view-bar";
import { Button } from "@/ui/primitives/button";
import { Skeleton } from "@/ui/primitives/skeleton";

type Panel =
  { mode: "row"; index: number; key?: RowKey } | { mode: "new"; copied?: RowDraft } | { mode: "bulk"; keys: RowKey[] };
type EditedCell = { index: number; key?: RowKey; column: Column; anchor: DOMRect };
type Question = { kind: "delete"; keys: RowKey[] } | { kind: "update"; keys: RowKey[]; row: RowSubmit };

const ignore = () => {};
const NO_ROWS: (Cell | null)[][] = [];
const PANEL_OPEN = { panel: true };
const idOf = (key: RowKey) => JSON.stringify(Object.values(key));

type TableDataViewProps = {
  address: TableAddress;
  connection: Connection;
  info: TableColumns;
  layoutName: string;
};

export function TableDataView({ address, connection, info, layoutName }: TableDataViewProps) {
  const { connectionId, database, schema, table } = address;
  const { system, capabilities } = connection;
  const { columns, rowKey, kind } = info;
  const { t } = useTranslation();
  const { locale } = useLocale();
  const errorText = useErrorText();
  const navigate = useNavigate();
  const location = useLocation();
  const isPhone = useDevice() === "phone";
  const { view, change } = useTableView();
  const { layout, change: changeLayout } = useColumnLayout(layoutName);
  const { search, page, offset, count } = useTableRows(address, view);
  const checkFilter = useFilterCheck(address);
  const changes = useRowChanges(address);
  const { setDirty, guard } = useUnsavedChanges();
  const [sample, setSample] = useState<RowPage>();
  const [selection, setSelection] = useState({ scope: "", ids: new Set<string>() });
  const [panel, setPanel] = useState<Panel>();
  const [panelCount, setPanelCount] = useState(0);
  const [editedCell, setEditedCell] = useState<EditedCell>();
  const [question, setQuestion] = useState<Question>();
  const [notice, setNotice] = useState<string>();
  const [isCopying, setIsCopying] = useState(false);

  const { data } = page;
  if (data?.rows.length && !sample) setSample(data);

  const rows = data?.rows ?? NO_ROWS;
  const keys = data?.keys ?? undefined;
  const canChange = rowKey.length > 0;
  const canInsert = kind !== "view" && kind !== "materializedView";
  const isPanelOpen = panel !== undefined && location.state?.panel === true;
  const ids = useMemo(() => rows.map((_, index) => (keys?.[index] ? idOf(keys[index]) : String(index))), [rows, keys]);

  const isSelectionCurrent = selection.scope === location.search;
  const checked = useMemo(
    () => new Set(isSelectionCurrent ? ids.flatMap((id, index) => (selection.ids.has(id) ? index : [])) : []),
    [ids, isSelectionCurrent, selection],
  );
  const checkedKeys = keys?.filter((_, index) => checked.has(index)) ?? [];

  const hrefOf = useCallback(
    ({ references }: Column) => {
      if (!references) return undefined;
      const target = tablePath(referencedTable({ connectionId, database, schema, table }, references));
      return (value: string) =>
        target +
        writeTableView({ ...FIRST_PAGE, filters: value ? [{ column: references.column, op: "eq", value }] : [] });
    },
    [connectionId, database, schema, table],
  );
  const shown = useMemo(() => shownColumns(columns, layout), [columns, layout]);
  const gridColumns = useMemo<GridColumn[]>(
    () =>
      shown.map(({ column, index, isPinned }) => ({
        index,
        name: column.name,
        kind: column.kind,
        detail: column.type,
        isPinned,
        width: layout.widths[column.name] ?? guessWidth(column.name, index, sample?.rows ?? NO_ROWS),
        hrefOf: hrefOf(column),
      })),
    [shown, layout.widths, sample, hrefOf],
  );

  const showPanel = (next: Panel) => {
    setNotice(undefined);
    setDirty(false);
    setEditedCell(undefined);
    setPanel(next);
    setPanelCount(panelCount + 1);
    if (!isPanelOpen) void navigate({ search: location.search }, { state: PANEL_OPEN });
  };
  const closePanel = () => {
    setDirty(false);
    setPanel(undefined);
    if (isPanelOpen) void navigate(-1);
  };
  const openRow = (index: number) => guard(() => showPanel({ mode: "row", index, key: keys?.[index] }));
  const openCell = ({ row, column: name, element }: CellEvent) => {
    const column = columns.find((candidate) => candidate.name === name);
    if (!column) return;
    const anchor = element.getBoundingClientRect();
    guard(() => setEditedCell({ index: row, key: keys?.[row], column, anchor }));
  };
  const clickCell = (event: CellEvent) => {
    const isJson = columns.some(({ name, kind }) => name === event.column && kind === "json");
    if (isPhone || isPanelOpen) openRow(event.row);
    else if (isJson && rows[event.row]?.[columns.findIndex(({ name }) => name === event.column)]) openCell(event);
  };
  const doubleClickCell = (event: CellEvent) => {
    const column = columns.find(({ name }) => name === event.column);
    if (canChange && column && !column.generated) openCell(event);
    else openRow(event.row);
  };

  const check = (indexes: number[], isChecked: boolean) => {
    if (page.isPlaceholderData) return;
    const next = new Set(isSelectionCurrent ? selection.ids : []);
    for (const index of indexes) {
      const id = ids[index];
      if (id === undefined) continue;
      if (isChecked) next.add(id);
      else next.delete(id);
    }
    setNotice(undefined);
    setSelection({ scope: location.search, ids: next });
  };
  const clearSelection = () => setSelection({ scope: "", ids: new Set() });

  const copyText = async (read: () => Promise<{ text: string; done: string }>) => {
    setIsCopying(true);
    try {
      const { text, done } = await read();
      await writeClipboard(text);
      setNotice(done);
    } catch (failure) {
      setNotice((failure as ApiError).status === undefined ? t("data.copyFailed") : errorText(failure as ApiError));
    } finally {
      setIsCopying(false);
    }
  };
  const copyRows = (format: CopyFormat) => {
    const isCut = [...checked].some((row) => shown.some(({ index }) => rows[row]?.[index]?.truncated));
    void copyText(async () => {
      const whole = isCut ? await changes.readWholePage(search) : undefined;
      const picked = whole
        ? whole.rows.filter((_, index) => {
            const key = whole.keys?.[index];
            return key ? selection.ids.has(idOf(key)) : checked.has(index);
          })
        : rows.filter((_, index) => checked.has(index));
      return {
        text: writeRows(format, { system, schema, table }, shown, picked),
        done: t("data.copied", { count: picked.length, value: formatNumber(picked.length, locale) }),
      };
    });
  };

  const saveRow = async ({ values, original }: RowSubmit) => {
    if (panel?.mode !== "row" || !panel.key) return;
    await changes.update.mutateAsync({ keys: [panel.key], values, original });
    setDirty(false);
    const key = keyAfter(panel.key, values);
    if (key) setPanel({ ...panel, key });
    else closePanel();
    setNotice(t("data.saved"));
  };
  const finishFile = (columnName: string) => {
    void changes.refresh();
    if (rowKey.includes(columnName)) closePanel();
    setNotice(t("data.saved"));
  };
  const insertRow = async ({ values }: RowSubmit) => {
    const { key } = await changes.insert.mutateAsync({ values });
    setDirty(false);
    if (key) setPanel({ mode: "row", index: -1, key });
    else closePanel();
    setNotice(t("data.inserted"));
  };
  const answer = () => {
    if (question?.kind === "delete") {
      changes.remove.mutate(question.keys, {
        onSuccess: ({ affected }) => {
          setQuestion(undefined);
          clearSelection();
          if (isPanelOpen) closePanel();
          setNotice(t("data.deleted", { count: affected, value: formatNumber(affected, locale) }));
        },
      });
    } else if (question) {
      changes.update.mutate(
        { keys: question.keys, values: question.row.values },
        {
          onSuccess: ({ affected }) => {
            setQuestion(undefined);
            closePanel();
            setNotice(t("data.updated", { count: affected, value: formatNumber(affected, locale) }));
          },
        },
      );
    }
  };
  const ask = (next: Question) => {
    changes.remove.reset();
    changes.update.reset();
    setQuestion(next);
  };

  const panelIndex =
    panel?.mode === "row" ? (panel.key && keys ? ids.indexOf(idOf(panel.key)) : panel.index) : undefined;
  const step = (index: number) => (rows[index] && panelIndex !== -1 ? () => openRow(index) : undefined);

  const renderPanel = () => {
    if (!panel || !isPanelOpen) return null;
    const close = () => guard(closePanel);
    if (panel.mode === "row") {
      const position = panelIndex ?? -1;
      return (
        <SidePanel
          title={
            position < 0
              ? t("data.oneRow")
              : t("data.rowTitle", { number: formatNumber(offset + position + 1, locale) })
          }
          onPrevious={step(position - 1)}
          onNext={step(position + 1)}
          onClose={close}
        >
          <RowPanel
            key={panel.key ? idOf(panel.key) : panel.index}
            address={address}
            info={info}
            system={system}
            hasRelated={capabilities.structure && canInsert}
            rowKey={canChange ? panel.key : undefined}
            cells={rows[position]}
            canInsert={canInsert}
            hrefOf={hrefOf}
            onSave={saveRow}
            onReadLatest={() => changes.readRow(panel.key ?? {})}
            onDirtyChange={setDirty}
            onLeaveEdit={guard}
            onFileSaved={finishFile}
            onClone={(copied) => guard(() => showPanel({ mode: "new", copied }))}
            onReadWhole={() => changes.readWholeRow(panel.key ?? {})}
            onDelete={() => panel.key && ask({ kind: "delete", keys: [panel.key] })}
          />
        </SidePanel>
      );
    }
    if (panel.mode === "new") {
      return (
        <SidePanel title={t("data.newRow")} onClose={close}>
          <RowForm
            key={panelCount}
            columns={columns}
            system={system}
            base={draftOfNewRow(columns, panel.copied, rowKey)}
            isNew
            submitLabel={t("data.insert")}
            onSubmit={insertRow}
            onDirtyChange={setDirty}
            onCancel={close}
          />
        </SidePanel>
      );
    }
    return (
      <SidePanel
        title={t("data.editRows", { count: panel.keys.length, value: formatNumber(panel.keys.length, locale) })}
        onClose={close}
      >
        <RowForm
          key={panelCount}
          columns={columns}
          system={system}
          submitLabel={t("data.review")}
          onSubmit={async (row) => ask({ kind: "update", keys: panel.keys, row })}
          onDirtyChange={setDirty}
          onCancel={close}
        />
      </SidePanel>
    );
  };

  const renderQuestion = () => {
    if (!question) return null;
    const cancel = { cancel: t("data.cancel"), onCancel: () => setQuestion(undefined), onConfirm: answer };
    const amount = { count: question.keys.length, value: formatNumber(question.keys.length, locale), table };
    const isDelete = question.kind === "delete";
    const { error, isPending } = isDelete ? changes.remove : changes.update;
    return (
      <ConfirmDialog
        title={t(isDelete ? "data.deleteTitle" : "data.updateTitle", amount)}
        description={
          isDelete
            ? t("data.deleteText", amount)
            : t("data.updateText", { ...amount, columns: Object.keys(question.row.values).join(", ") })
        }
        action={t(isDelete ? "data.deleteAction" : "data.updateAction", amount)}
        isDangerous={isDelete}
        isPending={isPending}
        error={error && <MutationError error={error} />}
        {...cancel}
      />
    );
  };

  const renderRows = () => {
    if (page.error) {
      return (
        <div className="flex-1 p-4 tablet:p-5">
          <RequestError
            error={page.error}
            title={t("data.loadFailed")}
            retrying={page.isFetching}
            onRetry={() => page.refetch()}
          />
        </div>
      );
    }
    if (data && rows.length === 0) {
      const isFiltered = view.filters.length > 0;
      const isPast = view.page > 1;
      return (
        <div className="flex-1 p-4 tablet:p-5">
          <EmptyState
            title={t(isPast ? "data.emptyPage" : isFiltered ? "data.noMatch" : "data.empty")}
            action={
              isPast ? (
                <Button onClick={() => change({ page: 1 })}>{t("data.firstPage")}</Button>
              ) : (
                isFiltered && <Button onClick={() => change({ filters: [] })}>{t("data.clearFilters")}</Button>
              )
            }
          >
            {t(isPast ? "data.emptyPageHint" : isFiltered ? "data.noMatchHint" : "data.emptyHint")}
          </EmptyState>
        </div>
      );
    }
    if (!data) {
      return (
        <div role="status" aria-label={t("app.loading")} className="flex flex-1 flex-col gap-5 p-4 tablet:p-5">
          {Array.from({ length: 8 }, (_, index) => (
            <Skeleton key={index} className="w-full" />
          ))}
        </div>
      );
    }
    return (
      <DataGrid
        label={table}
        columns={gridColumns}
        rows={rows}
        firstNumber={offset + 1}
        isBusy={page.isPlaceholderData}
        sorts={view.sorts}
        checked={checked}
        activeRow={isPanelOpen ? panelIndex : editedCell?.index}
        onSort={(name) => change({ sorts: nextSorts(view.sorts, name) })}
        onResize={(name, width) => changeLayout({ widths: { ...layout.widths, [name]: width } })}
        onCheck={check}
        onOpenRow={page.isPlaceholderData ? ignore : openRow}
        onCellClick={page.isPlaceholderData ? ignore : clickCell}
        onCellDoubleClick={page.isPlaceholderData ? ignore : doubleClickCell}
      />
    );
  };

  const editedIndex = editedCell ? columns.indexOf(editedCell.column) : -1;

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col [font-variant-ligatures:none]">
      <TableHeading address={address} current="data" kind={kind}>
        <RowsExport address={address} kind={kind} filters={view.filters} total={count.data} />
        {canInsert && <Button onClick={() => guard(() => showPanel({ mode: "new" }))}>{t("data.newRow")}</Button>}
      </TableHeading>
      <ViewBar
        columns={columns}
        view={view}
        layout={layout}
        isLoading={page.isFetching}
        hasRegex={capabilities.regex}
        onCheckFilter={checkFilter}
        onViewChange={change}
        onLayoutChange={changeLayout}
        onRefresh={() => void changes.refresh()}
      />
      {data && !page.error && (
        <p title={data.sql} className="truncate px-4 pb-2.5 font-mono text-xs text-muted tablet:px-5">
          {data.sql}
        </p>
      )}
      <div className="flex min-h-0 flex-1 border-t border-edge">
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">{renderRows()}</div>
        {renderPanel()}
      </div>
      {data && !page.error && (
        <RowsFooter
          page={view.page}
          offset={offset}
          rowCount={rows.length}
          hasMore={data.hasMore}
          total={count.data}
          selectedCount={checked.size}
          canChange={canChange}
          isCopying={isCopying}
          notice={notice}
          onPage={(next) => change({ page: next })}
          onCopy={copyRows}
          onEdit={() => guard(() => showPanel({ mode: "bulk", keys: checkedKeys }))}
          onDelete={() => ask({ kind: "delete", keys: checkedKeys })}
          onClear={clearSelection}
        />
      )}
      {editedCell && (
        <CellEditor
          key={`${editedCell.index}/${editedCell.column.name}`}
          address={address}
          system={system}
          column={editedCell.column}
          columnIndex={editedIndex}
          cell={rows[editedCell.index]?.[editedIndex] ?? null}
          rowKey={editedCell.key}
          canEdit={canChange && !editedCell.column.generated}
          startsInView={editedCell.column.kind === "json"}
          anchor={editedCell.anchor}
          onDirtyChange={setDirty}
          onSave={async (value, original) => {
            if (!editedCell.key) return;
            const { name } = editedCell.column;
            await changes.update.mutateAsync({
              keys: [editedCell.key],
              values: { [name]: value },
              original: { [name]: original },
            });
            setNotice(t("data.saved"));
          }}
          onFileSaved={() => {
            finishFile(editedCell.column.name);
            setEditedCell(undefined);
          }}
          onReadLatest={async () => (await changes.readRow(editedCell.key ?? {}))[editedIndex] ?? null}
          onCopy={(text) => void copyText(async () => ({ text, done: t("data.copiedValue") }))}
          onClose={() => {
            setDirty(false);
            setEditedCell(undefined);
          }}
        />
      )}
      {renderQuestion()}
    </div>
  );
}

const FIRST_PAGE = { sorts: [], page: 1, limit: 100 };
