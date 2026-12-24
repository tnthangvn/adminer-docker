use std::{mem, ops::Range};

use bytes::{Buf, Bytes, BytesMut};

const CHANGES: [&str; 5] = ["insert", "update", "delete", "merge", "into"];
const KEPT_WORDS: usize = 4;

pub enum Piece {
    Statement(Statement),
    CopyData(Bytes),
    CopyEnd,
    CopyCutOff,
    Command { text: String, line: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionControl {
    Begin,
    Commit,
    Undo,
}

pub struct Statement {
    pub text: Bytes,
    pub lead: usize,
    pub line: u64,
    pub copy_target: Option<Range<usize>>,
    words: Vec<String>,
    has_change: bool,
}

pub struct Splitter {
    text: BytesMut,
    at: usize,
    line: u64,
    is_complete: bool,
    state: State,
    begun: Option<(usize, u64)>,
    parentheses: usize,
    atomic_depth: usize,
    words: Vec<String>,
    first_word_end: usize,
    has_change: bool,
    word_before: WordBefore,
    next_text_escapes: bool,
    copy_target: Option<Range<usize>>,
}

#[derive(Clone)]
enum State {
    Code,
    Text { escapes: bool },
    Name,
    Dollar { tag: Bytes },
    LineComment,
    BlockComment { depth: usize },
    CopyLine,
    CopyData { is_line_start: bool },
}

#[derive(PartialEq)]
enum WordBefore {
    Begin,
    From { at: usize },
    Other,
}

enum Marker {
    Absent,
    Undecided,
    Present { length: usize },
}

impl Statement {
    pub fn only_reads(&self) -> bool {
        self.starts_with(&["select", "with", "values", "table"]) && !self.has_change
    }

    pub fn changes_rows(&self) -> bool {
        self.starts_with(&["insert", "update", "delete", "merge"])
            || self.starts_with(&["with"]) && self.has_change
    }

    pub fn transaction_control(&self) -> Option<TransactionControl> {
        let words: Vec<_> = self.words.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["begin", ..] | ["start", "transaction", ..] => Some(TransactionControl::Begin),
            ["commit" | "rollback", "prepared", ..]
            | ["rollback", "to", ..]
            | ["rollback", "work" | "transaction", "to", ..] => None,
            ["commit" | "end", ..] => Some(TransactionControl::Commit),
            ["rollback" | "abort", ..] | ["prepare", "transaction", ..] => {
                Some(TransactionControl::Undo)
            }
            _ => None,
        }
    }

    pub fn undoes_everything(&self) -> bool {
        self.transaction_control() == Some(TransactionControl::Undo)
            && !self.starts_with(&["prepare"])
    }

    pub fn opens_next_transaction(&self) -> bool {
        self.words.windows(2).any(|words| words == ["and", "chain"])
    }

    fn starts_with(&self, words: &[&str]) -> bool {
        let first_word = self.words.first();
        first_word.is_some_and(|word| words.contains(&word.as_str()))
    }
}

impl Splitter {
    pub fn new() -> Self {
        Self {
            text: BytesMut::new(),
            at: 0,
            line: 1,
            is_complete: false,
            state: State::Code,
            begun: None,
            parentheses: 0,
            atomic_depth: 0,
            words: Vec::new(),
            first_word_end: 0,
            has_change: false,
            word_before: WordBefore::Other,
            next_text_escapes: false,
            copy_target: None,
        }
    }

    pub fn push(&mut self, chunk: &[u8]) {
        self.text.extend_from_slice(chunk);
    }

    pub fn complete(&mut self) {
        self.is_complete = true;
    }

    pub fn next(&mut self) -> Option<Piece> {
        loop {
            match self.state.clone() {
                State::CopyLine => {
                    let end = self.line_end()?;
                    self.skip_to(end);
                    self.forget_skipped();
                    self.state = State::CopyData {
                        is_line_start: true,
                    };
                }
                State::CopyData { is_line_start } => return self.copy_data(is_line_start),
                _ if self.at == self.text.len() => {
                    if !self.is_complete || self.text.is_empty() {
                        return None;
                    }
                    self.state = State::Code;
                    return self.statement(self.at);
                }
                State::Code => {
                    if let Some(piece) = self.code()? {
                        return Some(piece);
                    }
                }
                State::Text { escapes } => self.quoted_text(escapes)?,
                State::Name => self.skip_past(b'"'),
                State::LineComment => self.skip_past(b'\n'),
                State::Dollar { tag } => self.dollar_quoted(&tag)?,
                State::BlockComment { depth } => self.block_comment(depth)?,
            }
        }
    }

    fn code(&mut self) -> Option<Option<Piece>> {
        let byte = self.text[self.at];
        let next = self.text.get(self.at + 1).copied();
        match (byte, next) {
            (b'-' | b'/', None) if !self.is_complete => return None,
            (b'-', Some(b'-')) => {
                self.state = State::LineComment;
                self.at += 2;
                return Some(None);
            }
            (b'/', Some(b'*')) => {
                self.state = State::BlockComment { depth: 1 };
                self.at += 2;
                return Some(None);
            }
            (b';', _) if self.parentheses == 0 && self.atomic_depth == 0 => {
                let statement = self.statement(self.at);
                self.text.advance(1);
                return Some(statement);
            }
            (b'\\', _) if self.begun.is_none() => {
                let end = self.line_end()?;
                let text = String::from_utf8_lossy(&self.text[self.at..end]);
                let command = Piece::Command {
                    text: text.trim_end().to_owned(),
                    line: self.line,
                };
                self.skip_to(end);
                self.forget_skipped();
                return Some(Some(command));
            }
            _ if byte.is_ascii_whitespace() => {
                self.skip_to(self.at + 1);
                if self.begun.is_none() && self.at == 1 {
                    self.forget_skipped();
                }
                return Some(None);
            }
            _ => {}
        }

        let word_end = self.word_end()?;
        let tag_end = self.tag_end()?;
        self.begun.get_or_insert((self.at, self.line));
        let escapes = mem::take(&mut self.next_text_escapes);
        if let Some(end) = word_end {
            self.note_word(end);
            self.at = end;
            return Some(None);
        }
        if let Some(end) = tag_end {
            let tag = Bytes::copy_from_slice(&self.text[self.at..end]);
            self.state = State::Dollar { tag };
            self.at = end;
            return Some(None);
        }
        match byte {
            b'\'' => self.state = State::Text { escapes },
            b'"' => self.state = State::Name,
            b'(' => self.parentheses += 1,
            b')' => self.parentheses = self.parentheses.saturating_sub(1),
            _ => {}
        }
        self.at += 1;
        Some(None)
    }

    fn word_end(&self) -> Option<Option<usize>> {
        let rest = &self.text[self.at..];
        if rest[0] == b'$' || !is_word(rest[0]) {
            return Some(None);
        }
        match rest.iter().position(|byte| !is_word(*byte)) {
            Some(length) => Some(Some(self.at + length)),
            None if self.is_complete => Some(Some(self.text.len())),
            None => None,
        }
    }

    fn tag_end(&self) -> Option<Option<usize>> {
        if self.text[self.at] != b'$' {
            return Some(None);
        }
        let tag = &self.text[self.at + 1..];
        match tag.iter().position(|b| *b == b'$' || !is_word(*b)) {
            Some(length) if tag[length] == b'$' && !tag[0].is_ascii_digit() => {
                Some(Some(self.at + length + 2))
            }
            None if !self.is_complete => None,
            _ => Some(None),
        }
    }

    fn note_word(&mut self, end: usize) {
        let word = &self.text[self.at..end];
        let is = |expected: &str| word.eq_ignore_ascii_case(expected.as_bytes());
        let starts_with = |expected: &str| self.words.first().is_some_and(|w| w == expected);
        self.next_text_escapes = is("e") && self.text.get(end) == Some(&b'\'');
        if self.atomic_depth > 0 {
            if is("case") {
                self.atomic_depth += 1;
            } else if is("end") {
                self.atomic_depth -= 1;
            }
        } else if self.word_before == WordBefore::Begin && is("atomic") && starts_with("create") {
            self.atomic_depth = 1;
        } else if let WordBefore::From { at } = self.word_before
            && is("stdin")
            && self.parentheses == 0
            && starts_with("copy")
        {
            self.copy_target = Some(self.first_word_end..at);
        }
        self.word_before = if is("begin") {
            WordBefore::Begin
        } else if is("from") {
            WordBefore::From { at: self.at }
        } else {
            WordBefore::Other
        };
        self.has_change |= CHANGES.into_iter().any(is);
        if self.words.is_empty() {
            self.first_word_end = end;
        }
        if self.words.len() < KEPT_WORDS {
            let word = String::from_utf8_lossy(word).to_ascii_lowercase();
            self.words.push(word);
        }
    }

    fn quoted_text(&mut self, escapes: bool) -> Option<()> {
        let rest = &self.text[self.at..];
        let is_special = |byte: &u8| *byte == b'\'' || escapes && *byte == b'\\';
        match rest.iter().position(is_special) {
            None => self.skip_to(self.text.len()),
            Some(length) if rest[length] == b'\'' => {
                self.skip_to(self.at + length + 1);
                self.next_text_escapes = escapes;
                self.state = State::Code;
            }
            Some(length) => {
                self.skip_to(self.at + length);
                if self.at + 1 == self.text.len() && !self.is_complete {
                    return None;
                }
                self.skip_to((self.at + 2).min(self.text.len()));
            }
        }
        Some(())
    }

    fn dollar_quoted(&mut self, tag: &[u8]) -> Option<()> {
        let rest = &self.text[self.at..];
        if let Some(length) = rest.windows(tag.len()).position(|part| part == tag) {
            self.skip_to(self.at + length + tag.len());
            self.state = State::Code;
            return Some(());
        }
        if self.is_complete {
            self.skip_to(self.text.len());
            return Some(());
        }
        self.skip_to(self.at + (rest.len() + 1).saturating_sub(tag.len()));
        None
    }

    fn block_comment(&mut self, depth: usize) -> Option<()> {
        let rest = &self.text[self.at..];
        let Some(length) = rest.iter().position(|b| matches!(b, b'/' | b'*')) else {
            self.skip_to(self.text.len());
            return Some(());
        };
        self.skip_to(self.at + length);
        let depth = match (self.text[self.at], self.text.get(self.at + 1)) {
            (_, None) if !self.is_complete => return None,
            (b'/', Some(b'*')) => depth + 1,
            (b'*', Some(b'/')) => depth - 1,
            _ => {
                self.at += 1;
                return Some(());
            }
        };
        self.at += 2;
        self.state = if depth == 0 {
            State::Code
        } else {
            State::BlockComment { depth }
        };
        Some(())
    }

    fn copy_data(&mut self, mut is_line_start: bool) -> Option<Piece> {
        let mut end = 0;
        loop {
            let rest = &self.text[end..];
            if is_line_start {
                match copy_marker(rest, self.is_complete) {
                    Marker::Absent => {}
                    Marker::Undecided => break,
                    Marker::Present { .. } if end > 0 => break,
                    Marker::Present { length } => {
                        self.skip_to(length);
                        self.forget_skipped();
                        self.state = State::Code;
                        return Some(Piece::CopyEnd);
                    }
                }
            }
            let Some(length) = rest.iter().position(|byte| *byte == b'\n') else {
                is_line_start &= rest.is_empty();
                end = self.text.len();
                break;
            };
            end += length + 1;
            self.line += 1;
            is_line_start = true;
        }
        self.state = State::CopyData { is_line_start };
        if end > 0 {
            return Some(Piece::CopyData(self.text.split_to(end).freeze()));
        }
        if self.is_complete {
            self.state = State::Code;
            return Some(Piece::CopyCutOff);
        }
        None
    }

    fn statement(&mut self, end: usize) -> Option<Piece> {
        let begun = self.begun.take();
        let words = mem::take(&mut self.words);
        let has_change = mem::take(&mut self.has_change);
        let copy_target = self.copy_target.take();
        self.parentheses = 0;
        self.atomic_depth = 0;
        self.word_before = WordBefore::Other;
        self.next_text_escapes = false;
        self.at = 0;
        let text = self.text.split_to(end).freeze();
        let (lead, line) = begun?;
        if copy_target.is_some() {
            self.state = State::CopyLine;
        }
        Some(Piece::Statement(Statement {
            text,
            lead,
            line,
            copy_target,
            words,
            has_change,
        }))
    }

    fn line_end(&self) -> Option<usize> {
        let rest = &self.text[self.at..];
        match rest.iter().position(|byte| *byte == b'\n') {
            Some(length) => Some(self.at + length + 1),
            None if self.is_complete => Some(self.text.len()),
            None => None,
        }
    }

    fn skip_past(&mut self, last: u8) {
        let rest = &self.text[self.at..];
        match rest.iter().position(|byte| *byte == last) {
            Some(length) => {
                self.skip_to(self.at + length + 1);
                self.state = State::Code;
            }
            None => self.skip_to(self.text.len()),
        }
    }

    fn skip_to(&mut self, end: usize) {
        let skipped = &self.text[self.at..end];
        self.line += skipped.iter().filter(|byte| **byte == b'\n').count() as u64;
        self.at = end;
    }

    fn forget_skipped(&mut self) {
        self.text.advance(self.at);
        self.at = 0;
    }
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$') || !byte.is_ascii()
}

fn copy_marker(line: &[u8], is_complete: bool) -> Marker {
    let length = match line {
        [b'\\', b'.', b'\n', ..] => 3,
        [b'\\', b'.', b'\r', b'\n', ..] => 4,
        [b'\\'] | [b'\\', b'.'] | [b'\\', b'.', b'\r'] if !is_complete => {
            return Marker::Undecided;
        }
        [b'\\', b'.'] | [b'\\', b'.', b'\r'] => line.len(),
        _ => return Marker::Absent,
    };
    Marker::Present { length }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn describe(piece: Piece) -> String {
        match piece {
            Piece::Statement(statement) => {
                let text = String::from_utf8(statement.text[statement.lead..].to_vec()).unwrap();
                format!("{}: {}", statement.line, text.trim_end())
            }
            Piece::CopyData(data) => format!("data {}", String::from_utf8_lossy(&data)),
            Piece::CopyEnd => "end".to_owned(),
            Piece::CopyCutOff => "cut off".to_owned(),
            Piece::Command { text, line } => format!("{line}: command {text}"),
        }
    }

    fn split(sql: &str, chunk_size: usize) -> Vec<String> {
        let mut splitter = Splitter::new();
        let mut pieces: Vec<String> = Vec::new();
        let mut take = |splitter: &mut Splitter| {
            while let Some(piece) = splitter.next() {
                let piece = describe(piece);
                match (pieces.last_mut(), piece.strip_prefix("data ")) {
                    (Some(last), Some(more)) if last.starts_with("data ") => last.push_str(more),
                    _ => pieces.push(piece),
                }
            }
        };
        for chunk in sql.as_bytes().chunks(chunk_size) {
            splitter.push(chunk);
            take(&mut splitter);
        }
        splitter.complete();
        take(&mut splitter);
        pieces
    }

    #[track_caller]
    fn assert_split(sql: &str, expected: &[&str]) {
        for chunk_size in [1, 2, 3, 7, sql.len().max(1)] {
            assert_eq!(split(sql, chunk_size), expected, "{chunk_size}: {sql}");
        }
    }

    #[test]
    fn splits_plain_statements() {
        assert_split("", &[]);
        assert_split(" ;; \n; -- nothing\n /* at all */ ;", &[]);
        assert_split("select 1", &["1: select 1"]);
        assert_split("select 1;\n\nselect 2 ;", &["1: select 1", "3: select 2"]);
        assert_split("\n-- note;\n/* a\n; */ select 1; ", &["4: select 1"]);
        assert_split(
            "select 1 -- it's; one\n+ 1;",
            &["1: select 1 -- it's; one\n+ 1"],
        );
        assert_split("select 5 - 3 / 2;", &["1: select 5 - 3 / 2"]);
    }

    #[test]
    fn leaves_quoted_semicolons_alone() {
        for statement in [
            "select 'a;b', 'it''s;', ''",
            r"select 'a\', ';'",
            r"select E'a\';b', e'\\', 'x;'",
            "select E'a'\n'b\\';c'",
            r"select U&'\0041;', B'1', X'1F', N';'",
            r"select type'a\', ';'",
            r#"select "a;b", "x""y;", "it's;""#,
            "select $$a;b$$, $tên$ $$;' $tag$ $tên$, $_1$;$_1$",
            "select a$b, a$1$ + 1",
            "select $1, $2::text",
            "select /* a; /* b; */ c; */ 1",
        ] {
            let next_line = 1 + statement.matches('\n').count();
            assert_split(
                &format!("{statement};select 2"),
                &[
                    &format!("1: {statement}"),
                    &format!("{next_line}: select 2"),
                ],
            );
        }
    }

    #[test]
    fn keeps_blocks_together() {
        for statement in [
            "CREATE RULE r AS ON INSERT TO t DO ALSO (INSERT INTO a VALUES (1); DELETE FROM b;)",
            "CREATE OR REPLACE FUNCTION f(a int) RETURNS int LANGUAGE sql BEGIN ATOMIC \
                SELECT CASE WHEN a > 1 THEN 1 ELSE 2 END; SELECT 3; END",
            "create procedure p() begin atomic insert into t values (1); end",
            "CREATE FUNCTION f() RETURNS void AS $f$ BEGIN PERFORM 1; END; $f$ LANGUAGE plpgsql",
        ] {
            assert_split(
                &format!("{statement};\nSELECT 2;"),
                &[&format!("1: {statement}"), "2: SELECT 2"],
            );
        }
        assert_split(
            "BEGIN; SELECT 1; END;",
            &["1: BEGIN", "1: SELECT 1", "1: END"],
        );
    }

    #[test]
    fn hands_over_copied_rows() {
        assert_split(
            "COPY \"a;b\" (x) FROM stdin;\n1;\\.\n\\\\.\n\n\\.\nselect 2;",
            &[
                "1: COPY \"a;b\" (x) FROM stdin",
                "data 1;\\.\n\\\\.\n\n",
                "end",
                "6: select 2",
            ],
        );
        assert_split(
            "copy t from stdin with (format csv);\r\na\r\n\\.\r\nselect 2",
            &[
                "1: copy t from stdin with (format csv)",
                "data a\r\n",
                "end",
                "4: select 2",
            ],
        );
        assert_split(
            "copy t from stdin;\n\\.\n",
            &["1: copy t from stdin", "end"],
        );
        assert_split(
            "copy t from stdin;\n1",
            &["1: copy t from stdin", "data 1", "cut off"],
        );
        assert_split("copy t from stdin", &["1: copy t from stdin", "cut off"]);
        assert_split(
            "copy t from stdin;\n1\n\\.",
            &["1: copy t from stdin", "data 1\n", "end"],
        );
        assert_split(
            "copy t to stdout; copy (select a from stdin) to stdout;",
            &[
                "1: copy t to stdout",
                "1: copy (select a from stdin) to stdout",
            ],
        );
    }

    #[test]
    fn recognises_transaction_control() {
        use TransactionControl::{Begin, Commit, Undo};
        for (sql, control, opens_next) in [
            ("BEGIN", Some(Begin), false),
            (
                "/* a */ start /* b */ TRANSACTION read only",
                Some(Begin),
                false,
            ),
            ("COMMIT", Some(Commit), false),
            ("commit work and chain", Some(Commit), true),
            ("END TRANSACTION AND NO CHAIN", Some(Commit), false),
            ("ROLLBACK", Some(Undo), false),
            ("ROLLBACK AND CHAIN", Some(Undo), true),
            ("ABORT WORK", Some(Undo), false),
            ("PREPARE TRANSACTION 'x'", Some(Undo), false),
            ("ROLLBACK TO a", None, false),
            ("ROLLBACK WORK TO SAVEPOINT a", None, false),
            ("ROLLBACK PREPARED 'x'", None, false),
            ("COMMIT PREPARED 'x'", None, false),
            ("SAVEPOINT a", None, false),
            ("RELEASE a", None, false),
            ("PREPARE a AS SELECT 1", None, false),
            ("SELECT 'BEGIN'", None, false),
        ] {
            let mut splitter = Splitter::new();
            splitter.push(sql.as_bytes());
            splitter.complete();
            let Some(Piece::Statement(statement)) = splitter.next() else {
                panic!("{sql}");
            };
            assert_eq!(statement.transaction_control(), control, "{sql}");
            assert_eq!(statement.opens_next_transaction(), opens_next, "{sql}");
        }
    }

    #[test]
    fn recognises_commands_of_psql() {
        assert_split(
            "-- dump\n\\restrict abc\n\nselect 1;\n\\connect it's\nselect '\n\\x';",
            &[
                "2: command \\restrict abc",
                "4: select 1",
                "5: command \\connect it's",
                "6: select '\n\\x'",
            ],
        );
    }

    #[test]
    fn survives_unfinished_input() {
        for sql in [
            "select 'a;",
            "select \"a;",
            "select $$a;",
            "select 1 /* ;",
            r"select E'\",
        ] {
            assert_split(sql, &[&format!("1: {sql}")]);
        }
    }
}
