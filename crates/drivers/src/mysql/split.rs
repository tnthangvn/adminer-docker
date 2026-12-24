use std::mem;

use bytes::{Buf, Bytes, BytesMut};
use ig_core::{AppError, ByteSource};

use crate::transfer::{Text, unreadable};

const DELIMITER: &[u8] = b"delimiter";
const SELECTS: [&str; 4] = ["select", "values", "table", "with"];
const SHOWS: [&str; 4] = ["show", "describe", "desc", "explain"];
const CHANGES: [&str; 5] = ["insert", "update", "delete", "replace", "load"];

pub struct Statement {
    text: Bytes,
    lead: usize,
    pub line: u64,
    words: Words,
}

#[derive(Default)]
struct Words {
    first: Vec<String>,
    last: String,
    has_change: bool,
    has_effect: bool,
    asks_about_last: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Rows,
    RowsWithEffect,
    Details,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Begin,
    Commit,
    Rollback,
}

impl Statement {
    pub fn sql(&self) -> Result<&str, AppError> {
        let text = std::str::from_utf8(&self.text[self.lead..]);
        let line = self.line;
        text.map(str::trim_end)
            .map_err(|_| unreadable(format!("line {line}: the text is not UTF-8")))
    }

    pub fn reading(&self) -> Reading {
        let words = &self.words;
        if words.starts_with(&SHOWS) || words.starts_with(&SELECTS) && words.asks_about_last {
            Reading::Details
        } else if !words.starts_with(&SELECTS) {
            Reading::Nothing
        } else if words.has_change || words.has_effect {
            Reading::RowsWithEffect
        } else {
            Reading::Rows
        }
    }

    pub fn changes_rows(&self) -> bool {
        self.words.starts_with(&CHANGES)
    }

    pub fn may_write(&self) -> bool {
        self.changes_rows() || self.words.starts_with(&["with"]) && self.words.has_change
    }

    pub fn control(&self) -> Option<Control> {
        let words: Vec<_> = self.words.first.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["begin", "not", ..] | ["rollback", "to", ..] | ["rollback", "work", "to"] => None,
            ["begin", ..] | ["start", "transaction", ..] => Some(Control::Begin),
            ["commit", ..] => Some(Control::Commit),
            ["rollback", ..] => Some(Control::Rollback),
            _ => None,
        }
    }
}

impl Words {
    fn starts_with(&self, words: &[&str]) -> bool {
        let first = self.first.first();
        first.is_some_and(|word| words.contains(&word.as_str()))
    }

    fn add(&mut self, word: String) {
        self.has_change |= CHANGES.contains(&word.as_str());
        self.has_effect |= matches!(word.as_str(), "into" | "nextval" | "setval")
            || word == "value" && self.last == "next";
        self.asks_about_last |= matches!(word.as_str(), "row_count" | "found_rows");
        if self.first.len() < 3 {
            self.first.push(word.clone());
        }
        self.last = word;
    }
}

pub struct Script<'a> {
    text: Text<'a>,
    splitter: Splitter,
}

impl<'a> Script<'a> {
    pub fn new(source: &'a mut dyn ByteSource) -> Self {
        Self {
            text: Text::new(source),
            splitter: Splitter::new(),
        }
    }

    pub async fn next(&mut self, has_escapes: bool) -> Result<Option<Statement>, AppError> {
        self.splitter.has_escapes = has_escapes;
        loop {
            let statement = self.splitter.next();
            if statement.is_some() || self.splitter.is_complete {
                return Ok(statement);
            }
            match self.text.next().await? {
                Some(chunk) => self.splitter.text.extend_from_slice(&chunk),
                None => self.splitter.is_complete = true,
            }
        }
    }
}

#[derive(Clone, Copy)]
enum State {
    Code,
    Quoted(u8),
    LineComment,
    BlockComment,
}

struct Splitter {
    text: BytesMut,
    at: usize,
    line: u64,
    is_complete: bool,
    has_escapes: bool,
    delimiter: Vec<u8>,
    state: State,
    begun: Option<(usize, u64)>,
    is_conditional: bool,
    words: Words,
}

impl Splitter {
    fn new() -> Self {
        Self {
            text: BytesMut::new(),
            at: 0,
            line: 1,
            is_complete: false,
            has_escapes: true,
            delimiter: b";".to_vec(),
            state: State::Code,
            begun: None,
            is_conditional: false,
            words: Words::default(),
        }
    }

    fn next(&mut self) -> Option<Statement> {
        loop {
            if self.at == self.text.len() {
                if !self.is_complete || self.text.is_empty() {
                    return None;
                }
                return self.statement(self.at);
            }
            match self.state {
                State::Code => {
                    if let Some(end) = self.code()? {
                        let statement = self.statement(end);
                        self.text.advance(self.delimiter.len());
                        if statement.is_some() {
                            return statement;
                        }
                    }
                }
                State::Quoted(quote) => self.quoted(quote)?,
                State::LineComment => {
                    let rest = &self.text[self.at..];
                    match rest.iter().position(|byte| *byte == b'\n') {
                        Some(length) => {
                            self.skip_to(self.at + length + 1);
                            self.state = State::Code;
                        }
                        None => self.skip_to(self.text.len()),
                    }
                }
                State::BlockComment => self.block_comment()?,
            }
        }
    }

    fn code(&mut self) -> Option<Option<usize>> {
        let rest = &self.text[self.at..];
        let byte = rest[0];
        let could_be = |marker: &[u8]| {
            !self.is_complete && rest.len() < marker.len() && marker.starts_with(rest)
        };
        if self.begun.is_none() && byte.eq_ignore_ascii_case(&DELIMITER[0]) {
            let length = rest.len().min(DELIMITER.len());
            if rest[..length].eq_ignore_ascii_case(&DELIMITER[..length]) {
                if rest.len() <= DELIMITER.len() && !self.is_complete {
                    return None;
                }
                let after = rest.get(DELIMITER.len());
                if length == DELIMITER.len() && after.is_none_or(u8::is_ascii_whitespace) {
                    return self.change_delimiter();
                }
            }
        }
        if !self.is_conditional {
            if rest.starts_with(&self.delimiter) {
                return Some(Some(self.at));
            }
            if could_be(&self.delimiter) {
                return None;
            }
        }
        match rest {
            _ if byte.is_ascii_whitespace() => {
                self.skip_to(self.at + 1);
                if self.begun.is_none() {
                    self.forget_skipped();
                }
                return Some(None);
            }
            [b'#', ..] => {
                self.state = State::LineComment;
                return Some(None);
            }
            [b'-', b'-', next, ..] if *next <= b' ' => {
                self.state = State::LineComment;
                self.at += 2;
                return Some(None);
            }
            [b'-', b'-'] if self.is_complete => {
                self.at += 2;
                return Some(None);
            }
            [b'-'] | [b'-', b'-'] | [b'/'] | [b'/', b'*'] | [b'/', b'*', b'M'] | [b'*']
                if !self.is_complete =>
            {
                return None;
            }
            [b'/', b'*', b'!', ..] | [b'/', b'*', b'M', b'!', ..] => self.is_conditional = true,
            [b'/', b'*', ..] => {
                self.state = State::BlockComment;
                self.at += 2;
                return Some(None);
            }
            [b'*', b'/', ..] if self.is_conditional => {
                self.is_conditional = false;
                self.at += 1;
            }
            _ => {}
        }
        if is_word(byte) {
            let length = rest.iter().position(|byte| !is_word(*byte));
            let end = match length {
                Some(length) => self.at + length,
                None if self.is_complete => self.text.len(),
                None => return None,
            };
            self.note_word(end);
            self.begun.get_or_insert((self.at, self.line));
            self.at = end;
            return Some(None);
        }
        self.begun.get_or_insert((self.at, self.line));
        if matches!(byte, b'\'' | b'"' | b'`') {
            self.state = State::Quoted(byte);
        }
        self.at += 1;
        Some(None)
    }

    fn change_delimiter(&mut self) -> Option<Option<usize>> {
        let rest = &self.text[self.at..];
        let end = match rest.iter().position(|byte| *byte == b'\n') {
            Some(length) => self.at + length,
            None if self.is_complete => self.text.len(),
            None => return None,
        };
        let line = self.text[self.at + DELIMITER.len()..end].trim_ascii();
        let word = line.split(u8::is_ascii_whitespace).next();
        if let Some(word) = word.filter(|word| !word.is_empty()) {
            self.delimiter = word.to_vec();
        }
        self.skip_to(end);
        self.forget_skipped();
        Some(None)
    }

    fn note_word(&mut self, end: usize) {
        let word = String::from_utf8_lossy(&self.text[self.at..end]).to_ascii_lowercase();
        let is_version =
            self.is_conditional && word.bytes().all(|c| c.is_ascii_digit() || c == b'm');
        if !is_version {
            self.words.add(word);
        }
    }

    fn quoted(&mut self, quote: u8) -> Option<()> {
        let has_escapes = self.has_escapes && quote != b'`';
        let rest = &self.text[self.at..];
        let is_special = |byte: &u8| *byte == quote || has_escapes && *byte == b'\\';
        match rest.iter().position(is_special) {
            None => self.skip_to(self.text.len()),
            Some(length) if rest[length] == quote => {
                self.skip_to(self.at + length + 1);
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

    fn block_comment(&mut self) -> Option<()> {
        let rest = &self.text[self.at..];
        if let Some(length) = rest.windows(2).position(|pair| pair == b"*/") {
            self.skip_to(self.at + length + 2);
            self.state = State::Code;
            return Some(());
        }
        let is_undecided = rest.last() == Some(&b'*') && !self.is_complete;
        self.skip_to(self.text.len() - usize::from(is_undecided));
        (!is_undecided).then_some(())
    }

    fn statement(&mut self, end: usize) -> Option<Statement> {
        let text = self.text.split_to(end).freeze();
        self.at = 0;
        self.state = State::Code;
        self.is_conditional = false;
        let words = mem::take(&mut self.words);
        let (lead, line) = self.begun.take()?;
        Some(Statement {
            text,
            lead,
            line,
            words,
        })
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
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(sql: &str, size: usize, has_escapes: bool) -> Vec<String> {
        let mut splitter = Splitter::new();
        splitter.has_escapes = has_escapes;
        let mut found = Vec::new();
        let mut take = |splitter: &mut Splitter| {
            while let Some(statement) = splitter.next() {
                found.push(format!("{}: {}", statement.line, statement.sql().unwrap()));
            }
        };
        for chunk in sql.as_bytes().chunks(size) {
            splitter.text.extend_from_slice(chunk);
            take(&mut splitter);
        }
        splitter.is_complete = true;
        take(&mut splitter);
        found
    }

    #[track_caller]
    fn assert_split(sql: &str, expected: &[&str]) {
        for size in [1, 2, 3, 7, sql.len().max(1)] {
            assert_eq!(split(sql, size, true), expected, "{size}: {sql}");
        }
    }

    #[test]
    fn splits_plain_statements() {
        assert_split("", &[]);
        assert_split(" ;; \n; -- nothing\n /* at all; */ ; # none", &[]);
        assert_split("select 1", &["1: select 1"]);
        assert_split("select 1;\n\nselect 2 ;", &["1: select 1", "3: select 2"]);
        assert_split("\n-- note;\n/* a\n; */ select 1; ", &["4: select 1"]);
        assert_split(
            "select 1 -- it's; one\n+ 1;",
            &["1: select 1 -- it's; one\n+ 1"],
        );
        assert_split("select 5--3 / 2 * 1;", &["1: select 5--3 / 2 * 1"]);
        assert_split("delimit; describe t;", &["1: delimit", "1: describe t"]);
    }

    #[test]
    fn leaves_quoted_semicolons_alone() {
        for statement in [
            "select 'a;b', 'it''s;', ''",
            r"select 'a\';b', '\\', 'x;'",
            r#"select "a\";b", "x"";y""#,
            r"select `a;b`, `x``;y`, `\`",
            "select 1 # a; b\n, 2",
            "select /* a; */ 1",
            "/*!40101 SET NAMES utf8mb4; */",
            "/*M!100101 SELECT 1; */",
        ] {
            let next_line = 1 + statement.matches('\n').count();
            let expected = [format!("1: {statement}"), format!("{next_line}: select 2")];
            let expected = expected.each_ref().map(String::as_str);
            assert_split(&format!("{statement};select 2"), &expected);
        }
    }

    #[test]
    fn follows_the_delimiter_of_the_mysql_client() {
        assert_split(
            "DELIMITER ;;\nCREATE TRIGGER a BEGIN x; END ;;\nselect ';;';;\ndelimiter ;\nselect 1; select 2",
            &[
                "2: CREATE TRIGGER a BEGIN x; END",
                "3: select ';;'",
                "5: select 1",
                "5: select 2",
            ],
        );
        assert_split(
            "delimiter $$ \r\nbegin; end$$ select 1$$\r\nDelimiter //\nselect 4 / 2//",
            &["2: begin; end", "2: select 1", "4: select 4 / 2"],
        );
    }

    #[test]
    fn follows_the_escape_mode() {
        let sql = r"select '\'; select '\\';";

        assert_eq!(split(sql, 3, false), [r"1: select '\'", r"1: select '\\'"]);
        assert_eq!(split(sql, 3, true), [r"1: select '\'; select '\\';"]);
    }

    #[test]
    fn survives_unfinished_input() {
        for sql in [
            "select 'a;",
            "select `a;",
            "select 1 /* ;",
            r"select '\",
            "/*! a;",
        ] {
            assert_split(sql, &[&format!("1: {sql}")]);
        }
    }

    #[test]
    fn agrees_with_the_editor_of_the_interface() {
        let cases = include_str!("split-cases.json");
        let cases: Vec<serde_json::Value> = serde_json::from_str(cases).unwrap();
        for case in cases {
            let found = split(case["sql"].as_str().unwrap(), 3, true);
            let texts = found.iter().map(|text| text.split_once(": ").unwrap().1);
            let texts: Vec<_> = texts.collect();
            assert_eq!(serde_json::json!(texts), case["statements"], "{case}");
        }
    }

    fn first(sql: &str) -> Statement {
        let mut splitter = Splitter::new();
        splitter.text.extend_from_slice(sql.as_bytes());
        splitter.is_complete = true;
        splitter.next().unwrap()
    }

    #[test]
    fn tells_reading_from_changing() {
        let read = |sql| (first(sql).reading(), first(sql).changes_rows());

        for (sql, expected) in [
            ("(select 1)", (Reading::Rows, false)),
            (
                "with a as (select 1) select * from a",
                (Reading::Rows, false),
            ),
            ("select 'x into y', `into`", (Reading::Rows, false)),
            (
                "select 1 into outfile 'x'",
                (Reading::RowsWithEffect, false),
            ),
            (
                "select id from t for update",
                (Reading::RowsWithEffect, false),
            ),
            ("select next value for s", (Reading::RowsWithEffect, false)),
            ("select row_count()", (Reading::Details, false)),
            ("show tables", (Reading::Details, false)),
            (
                "/*!40000 insert into a values (1) */",
                (Reading::Nothing, true),
            ),
            ("call p()", (Reading::Nothing, false)),
        ] {
            assert_eq!(read(sql), expected, "{sql}");
        }
    }

    #[test]
    fn recognises_transaction_control() {
        let begin = Some(Control::Begin);
        let commit = Some(Control::Commit);
        let rollback = Some(Control::Rollback);
        for (sql, expected) in [
            ("BEGIN", begin),
            ("begin work", begin),
            ("Start /* x */ Transaction read only", begin),
            ("COMMIT AND CHAIN", commit),
            ("/*!40000 commit */", commit),
            ("ROLLBACK", rollback),
            ("rollback and chain", rollback),
            ("rollback to savepoint a", None),
            ("rollback work to a", None),
            ("begin not atomic select 1", None),
            ("savepoint a", None),
            ("start replica", None),
        ] {
            assert_eq!(first(sql).control(), expected, "{sql}");
        }
    }
}
