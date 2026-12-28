import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import type { System } from "@/client/api/generated/model";
import type { ExplainRequest, RunRequest } from "@/client/hooks/use-sql-run";
import { addToHistory, clearHistory, readDraft, readHistory, writeDraft } from "@/client/sql/saved-sql";
import { DEFAULT_ROW_LIMIT, readRowLimit } from "@/ui/organisms/sql-editor/row-limit";
import { SqlEditor } from "@/ui/organisms/sql-editor/sql-editor";
import { SqlHistory } from "@/ui/organisms/sql-editor/sql-history";
import { type SqlActivity, type SqlOptions, SqlToolbar } from "@/ui/organisms/sql-editor/sql-toolbar";
import type { SqlMark, SqlTable, SqlTarget } from "@/ui/organisms/sql-editor/types";

export type SqlWorkspaceProps = {
  scope: string;
  system: System;
  place: string;
  tables: SqlTable[];
  activity: SqlActivity;
  marks: SqlMark[];
  header?: ReactNode;
  isServerLevel?: boolean;
  onRun: (request: RunRequest) => void;
  onExplain: (request: ExplainRequest) => void;
  onCancel: () => void;
  children?: ReactNode;
};

const NOTHING: SqlTarget = { sql: "", from: 0, isSelection: false, statements: 0 };

export function SqlWorkspace(props: SqlWorkspaceProps) {
  return <Workspace key={props.scope} {...props} />;
}

function Workspace({
  scope,
  system,
  place,
  tables,
  activity,
  marks,
  header,
  isServerLevel,
  onRun,
  onExplain,
  onCancel,
  children,
}: SqlWorkspaceProps) {
  const { t } = useTranslation();
  const [text, setText] = useState(() => readDraft(scope));
  const [history, setHistory] = useState(() => readHistory(scope));
  const [target, setTarget] = useState(NOTHING);
  const [options, setOptions] = useState<SqlOptions>({
    rowLimit: String(DEFAULT_ROW_LIMIT),
    stopOnError: true,
    transaction: false,
  });

  const change = (next: string) => {
    setText(next);
    writeDraft(scope, next);
  };
  const run = ({ sql, from }: Pick<SqlTarget, "sql" | "from">) => {
    const rowLimit = readRowLimit(options.rowLimit);
    if (activity !== "idle" || sql.trim() === "" || rowLimit === null) return;
    setHistory(addToHistory(scope, sql, Date.now()));
    const { transaction } = options;
    onRun({ sql, from, rowLimit, stopOnError: transaction || options.stopOnError, transaction });
  };
  const runAll = () => target.statements > 0 && run({ sql: text, from: 0 });

  return (
    <div className="flex min-h-0 flex-1 flex-col desktop:flex-row">
      <h1 className="sr-only">{t("query.title")}</h1>
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        {header}
        <div className="h-[190px] shrink-0 tablet:h-[min(300px,28vh)] desktop:h-[min(300px,40vh)]">
          <SqlEditor
            value={text}
            system={system}
            place={place}
            tables={tables}
            marks={marks}
            onChange={change}
            onTarget={setTarget}
            onRun={run}
            onRunAll={runAll}
          />
        </div>
        <SqlToolbar
          target={target}
          options={options}
          activity={activity}
          onOptions={setOptions}
          onRun={() => run(target)}
          onRunAll={runAll}
          onExplain={(analyze) => onExplain({ sql: target.sql, from: target.from, analyze })}
          onCancel={onCancel}
        />
        <div className="min-h-0 flex-1 overflow-auto">{children}</div>
      </div>
      <SqlHistory
        entries={history}
        isServerLevel={isServerLevel}
        onUse={change}
        onClear={() => {
          clearHistory(scope);
          setHistory([]);
        }}
      />
    </div>
  );
}
