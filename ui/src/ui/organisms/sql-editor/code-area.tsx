import { acceptCompletion, autocompletion, closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { MySQL, PostgreSQL, sql, SQLDialect, SQLite, type SQLNamespace } from "@codemirror/lang-sql";
import { bracketMatching, HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { setDiagnostics } from "@codemirror/lint";
import { Compartment, EditorState, Facet, Prec, RangeSetBuilder, StateField, Transaction } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  drawSelection,
  EditorView,
  keymap,
  lineNumbers,
  placeholder,
} from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { useEffect, useRef, useState } from "react";
import { System } from "@/client/api/generated/model";
import { splitStatements, type Statement, statementAt, takePart } from "@/client/sql/statements";
import type { CodeAreaProps, SqlTarget } from "@/ui/organisms/sql-editor/types";

const LOOK = EditorView.theme({
  "&": { height: "100%", color: "var(--fg)", backgroundColor: "var(--ink)", fontSize: "inherit" },
  "&.cm-focused": { outline: "none" },
  "&.cm-focused::after": {
    content: '""',
    position: "absolute",
    inset: "0",
    zIndex: "250",
    border: "2px solid var(--amber)",
    pointerEvents: "none",
  },
  ".cm-scroller": {
    fontFamily: "var(--font-mono)",
    fontVariantLigatures: "none",
    lineHeight: "22px",
    overflow: "auto",
  },
  ".cm-content": { padding: "14px 0", caretColor: "var(--fg)" },
  ".cm-line": { padding: "0 16px" },
  ".cm-gutters": { backgroundColor: "var(--ink)", color: "var(--muted)", borderRight: "1px solid var(--rule)" },
  ".cm-lineNumbers .cm-gutterElement": { minWidth: "44px", padding: "0 12px 0 0" },
  ".cm-cursor": { borderLeftColor: "var(--fg)" },
  ".cm-placeholder": { color: "var(--muted)" },
  "& .cm-selectionBackground, &.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground": {
    backgroundColor: "color-mix(in srgb, var(--amber) 28%, transparent)",
  },
  ".cm-target": { backgroundColor: "var(--sel)" },
  ".cm-matchingBracket, &.cm-focused .cm-matchingBracket": {
    backgroundColor: "var(--raise)",
    outline: "1px solid var(--wire)",
  },
  ".cm-tooltip": {
    backgroundColor: "var(--panel)",
    border: "1px solid var(--edge)",
    borderRadius: "7px",
    color: "var(--fg)",
    overflow: "hidden",
  },
  ".cm-tooltip.cm-tooltip-autocomplete > ul": { fontFamily: "var(--font-mono)", maxWidth: "min(480px, 90vw)" },
  ".cm-tooltip.cm-tooltip-autocomplete > ul > li": { padding: "4px 10px" },
  ".cm-tooltip.cm-tooltip-autocomplete > ul > li[aria-selected]": {
    backgroundColor: "var(--raise)",
    color: "var(--fg)",
  },
  ".cm-completionMatchedText": { color: "var(--here)", textDecoration: "none" },
  ".cm-diagnostic": { padding: "6px 10px", maxWidth: "min(480px, 90vw)" },
  ".cm-diagnostic-error": { borderLeftColor: "var(--bin)" },
  ".cm-lintRange-error": {
    backgroundImage: "none",
    textDecoration: "underline wavy var(--bin)",
    textUnderlineOffset: "3px",
  },
  ".cm-lintPoint-error:after": { borderBottomColor: "var(--bin)" },
});

const COLORS = syntaxHighlighting(
  HighlightStyle.define([
    { tag: [tags.keyword, tags.bool, tags.null], color: "var(--link)" },
    { tag: [tags.string, tags.special(tags.string)], color: "var(--str)" },
    { tag: tags.number, color: "var(--num)" },
    { tag: [tags.typeName, tags.standard(tags.name)], color: "var(--date)" },
    { tag: tags.comment, color: "var(--muted)", fontStyle: "italic" },
  ]),
);

const DIALECTS: Record<System, SQLDialect> = {
  mysql: SQLDialect.define({ ...MySQL.spec, backslashEscapes: true }),
  postgresql: PostgreSQL,
  redis: PostgreSQL,
  sqlite: SQLite,
};

const systemOf = Facet.define<System, System>({ combine: ([system = System.postgresql]) => system });
const split = (state: EditorState) => splitStatements(state.doc.toString(), state.facet(systemOf));

const statementList = StateField.define<Statement[]>({
  create: split,
  update: (list, change) => (change.docChanged ? split(change.state) : list),
});

const targetLine = Decoration.line({ class: "cm-target" });

const targetHighlight = EditorView.decorations.compute([statementList, "selection"], (state): DecorationSet => {
  const statements = state.field(statementList);
  const { empty, head } = state.selection.main;
  const target = statements.length > 1 && empty ? statementAt(state.doc.toString(), statements, head) : null;
  const lines = new RangeSetBuilder<Decoration>();
  if (target) {
    const last = state.doc.lineAt(target.to).number;
    for (let line = state.doc.lineAt(target.from).number; line <= last; line += 1) {
      const { from } = state.doc.line(line);
      lines.add(from, from, targetLine);
    }
  }
  return lines.finish();
});

function targetOf(state: EditorState): SqlTarget {
  const statements = state.field(statementList);
  const { from, to, empty, head } = state.selection.main;
  const text = state.doc.toString();
  const isSelection = !empty && text.slice(from, to).trim() !== "";
  const part = isSelection ? { from, to } : statementAt(text, statements, head);
  const taken = part ? takePart(text, part, state.facet(systemOf)) : { sql: "", from: 0 };
  return { ...taken, isSelection, statements: statements.length };
}

function markedEnd(text: string, from: number): number {
  return from + (/^(?:[\p{L}\p{N}_$]+|\S)/u.exec(text.slice(from, from + 200))?.[0].length ?? 0);
}

export function CodeArea({
  value,
  label,
  hint,
  suggestionsLabel,
  system,
  place,
  tables,
  marks,
  onChange,
  onTarget,
  onRun,
  onRunAll,
}: CodeAreaProps) {
  const parentRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView>(null);
  const knownText = useRef(value);
  const [[languagePart, labelPart]] = useState(() => [new Compartment(), new Compartment()] as const);
  const handlers = useRef({ onChange, onTarget, onRun, onRunAll });
  useEffect(() => {
    handlers.current = { onChange, onTarget, onRun, onRunAll };
  }, [onChange, onTarget, onRun, onRunAll]);

  useEffect(() => {
    const view = new EditorView({
      parent: parentRef.current!,
      state: EditorState.create({
        doc: knownText.current,
        selection: { anchor: knownText.current.length },
        extensions: [
          Prec.highest(
            keymap.of([
              {
                key: "Mod-Shift-Enter",
                run: () => {
                  handlers.current.onRunAll();
                  return true;
                },
              },
              {
                key: "Mod-Enter",
                run: ({ state }) => {
                  handlers.current.onRun(targetOf(state));
                  return true;
                },
              },
              { key: "Tab", run: acceptCompletion },
            ]),
          ),
          lineNumbers(),
          history(),
          drawSelection(),
          bracketMatching(),
          closeBrackets(),
          autocompletion({ icons: false }),
          keymap.of([...closeBracketsKeymap, ...defaultKeymap, ...historyKeymap]),
          systemOf.of(system),
          statementList,
          targetHighlight,
          LOOK,
          COLORS,
          languagePart.of([]),
          labelPart.of([]),
          EditorView.updateListener.of((update) => {
            if (update.docChanged) {
              knownText.current = update.state.doc.toString();
              handlers.current.onChange(knownText.current);
            }
            if (update.docChanged || update.selectionSet) handlers.current.onTarget(targetOf(update.state));
          }),
        ],
      }),
    });
    viewRef.current = view;
    handlers.current.onTarget(targetOf(view.state));
    return () => {
      viewRef.current = null;
      view.destroy();
    };
  }, [languagePart, labelPart, system]);

  useEffect(() => {
    viewRef.current!.dispatch({
      effects: labelPart.reconfigure([
        EditorView.contentAttributes.of({ "aria-label": label, autocapitalize: "off", autocorrect: "off" }),
        placeholder(hint),
        EditorState.phrases.of({ Completions: suggestionsLabel }),
      ]),
    });
  }, [labelPart, label, hint, suggestionsLabel]);

  useEffect(() => {
    const names: SQLNamespace = Object.fromEntries(
      tables.map((table) => [table.name.replaceAll(".", "\\."), table.columns]),
    );
    viewRef.current!.dispatch({
      effects: languagePart.reconfigure(
        sql({
          dialect: DIALECTS[system],
          schema: { [place.replaceAll(".", "\\.")]: names },
          defaultSchema: place,
          upperCaseKeywords: true,
        }),
      ),
    });
  }, [languagePart, system, place, tables]);

  useEffect(() => {
    const view = viewRef.current!;
    if (value === knownText.current) return;
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: value },
      selection: { anchor: value.length },
      annotations: Transaction.userEvent.of("input.paste"),
      scrollIntoView: true,
    });
    view.focus();
  }, [value]);

  useEffect(() => {
    const view = viewRef.current!;
    const { length } = view.state.doc;
    const text = view.state.doc.toString();
    const places = marks
      .map(({ from, message }) => {
        const start = Math.min(from, length);
        return { from: start, to: markedEnd(text, start), severity: "error" as const, message };
      })
      .sort((a, b) => a.from - b.from);
    view.dispatch(setDiagnostics(view.state, places));
    if (places[0]) view.dispatch({ effects: EditorView.scrollIntoView(places[0].from, { y: "nearest" }) });
  }, [marks]);

  return <div ref={parentRef} className="h-full min-w-0 text-base tablet:text-[13px]" />;
}
