export type SqlTable = { name: string; columns: string[] };

export type SqlMark = { from: number; message: string };

export type SqlTarget = { sql: string; from: number; isSelection: boolean; statements: number };

export type CodeAreaProps = {
  value: string;
  label: string;
  hint: string;
  suggestionsLabel: string;
  schema: string;
  tables: SqlTable[];
  marks: SqlMark[];
  onChange: (value: string) => void;
  onTarget: (target: SqlTarget) => void;
  onRun: (target: SqlTarget) => void;
  onRunAll: () => void;
};
