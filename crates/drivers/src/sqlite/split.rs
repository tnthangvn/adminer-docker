use std::mem;

use bytes::{Bytes, BytesMut};
use ig_core::AppError;

use crate::transfer::unreadable;

const KEPT_WORDS: usize = 6;

pub struct Statement {
    text: Bytes,
    pub line: u64,
    pub words: Vec<String>,
}

#[derive(Clone, Copy)]
enum State {
    Code,
    Word,
    Quoted { end: u8 },
    LineComment,
    BlockComment,
}

#[derive(Clone, Copy, PartialEq)]
enum Previous {
    Semicolon,
    End,
    Other,
}

pub struct Splitter {
    text: BytesMut,
    at: usize,
    line: u64,
    is_complete: bool,
    state: State,
    word_start: usize,
    begun: Option<(usize, u64)>,
    words: Vec<String>,
    previous: Previous,
}

impl Statement {
    pub fn sql(&self) -> Result<&str, AppError> {
        match std::str::from_utf8(&self.text) {
            Ok(text) if !text.contains('\0') => Ok(text.trim_end()),
            _ => {
                let line = self.line;
                Err(unreadable(format!("line {line}: the text is not UTF-8")))
            }
        }
    }

    pub fn starts_with(&self, words: &[&str]) -> bool {
        self.words.len() >= words.len() && self.words.iter().zip(words).all(|(a, b)| a == b)
    }

    pub fn undoes_everything(&self) -> bool {
        self.starts_with(&["ROLLBACK"]) && !self.words.iter().any(|word| word == "TO")
    }

    pub fn changes_rows(&self) -> bool {
        let first = self.words.first().map(String::as_str);
        matches!(
            first,
            Some("INSERT" | "UPDATE" | "DELETE" | "REPLACE" | "WITH")
        )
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
            word_start: 0,
            begun: None,
            words: Vec::new(),
            previous: Previous::Other,
        }
    }

    pub fn push(&mut self, chunk: &[u8]) {
        self.text.extend_from_slice(chunk);
    }

    pub fn complete(&mut self) {
        self.is_complete = true;
    }

    pub fn next(&mut self) -> Option<Statement> {
        while let Some(&byte) = self.text.get(self.at) {
            match self.state {
                State::Code => {
                    let next = self.text.get(self.at + 1).copied();
                    if matches!(byte, b'-' | b'/') && next.is_none() && !self.is_complete {
                        return None;
                    }
                    match (byte, next) {
                        (b'-', Some(b'-')) => self.state = State::LineComment,
                        (b'/', Some(b'*')) => {
                            self.at += 1;
                            self.state = State::BlockComment;
                        }
                        (b';', _) if self.is_inside_trigger() => {
                            self.previous = Previous::Semicolon;
                        }
                        (b';', _) => match self.take() {
                            Some(statement) => return Some(statement),
                            None => continue,
                        },
                        _ if byte.is_ascii_whitespace() => {}
                        _ => self.begin_token(byte),
                    }
                }
                State::Word if is_word(byte) => {}
                State::Word => {
                    self.finish_word();
                    continue;
                }
                State::Quoted { end } if byte == end => self.state = State::Code,
                State::LineComment if byte == b'\n' => self.state = State::Code,
                State::BlockComment if byte == b'*' => match self.text.get(self.at + 1) {
                    Some(b'/') => {
                        self.at += 1;
                        self.state = State::Code;
                    }
                    None if !self.is_complete => return None,
                    _ => {}
                },
                _ => {}
            }
            self.line += u64::from(byte == b'\n');
            self.at += 1;
        }
        if !self.is_complete {
            return None;
        }
        if matches!(self.state, State::Word) {
            self.finish_word();
        }
        self.take()
    }

    fn begin_token(&mut self, byte: u8) {
        if self.begun.is_none() {
            self.begun = Some((self.at, self.line));
        }
        self.word_start = self.at;
        self.state = match byte {
            b'\'' | b'"' | b'`' => State::Quoted { end: byte },
            b'[' => State::Quoted { end: b']' },
            _ if is_word(byte) => State::Word,
            _ => State::Code,
        };
        if !matches!(self.state, State::Word) {
            self.previous = Previous::Other;
        }
    }

    fn finish_word(&mut self) {
        let word = &self.text[self.word_start..self.at];
        let ends_body = self.previous == Previous::Semicolon && word.eq_ignore_ascii_case(b"END");
        self.previous = if ends_body {
            Previous::End
        } else {
            Previous::Other
        };
        if self.words.len() < KEPT_WORDS {
            let word = String::from_utf8_lossy(word).to_uppercase();
            self.words.push(word);
        }
        self.state = State::Code;
    }

    fn is_inside_trigger(&self) -> bool {
        let is_explained = self.words.first().is_some_and(|word| word == "EXPLAIN");
        let mut words = self.words.iter().map(String::as_str).filter(|word| {
            !matches!(*word, "TEMP" | "TEMPORARY")
                && !(is_explained && matches!(*word, "EXPLAIN" | "QUERY" | "PLAN"))
        });
        self.previous != Previous::End
            && words.next() == Some("CREATE")
            && words.next() == Some("TRIGGER")
    }

    fn take(&mut self) -> Option<Statement> {
        let end = mem::take(&mut self.at);
        let text = self.text.split_to(self.text.len().min(end + 1)).freeze();
        let words = mem::take(&mut self.words);
        self.state = State::Code;
        self.previous = Previous::Other;
        let (start, line) = self.begun.take()?;
        Some(Statement {
            text: text.slice(start..end),
            line,
            words,
        })
    }
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$') || !byte.is_ascii()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(text: &str, size: usize) -> Vec<(String, u64)> {
        let mut splitter = Splitter::new();
        let mut found = Vec::new();
        let mut take = |splitter: &mut Splitter| {
            while let Some(statement) = splitter.next() {
                found.push((statement.sql().unwrap().to_owned(), statement.line));
            }
        };
        for chunk in text.as_bytes().chunks(size) {
            splitter.push(chunk);
            take(&mut splitter);
        }
        splitter.complete();
        take(&mut splitter);
        found
    }

    #[test]
    fn splits_in_chunks_of_any_size() {
        let trigger = "CREATE TEMP TRIGGER t AFTER INSERT ON a BEGIN
  SELECT CASE WHEN 1 THEN 2 END; -- END;
  DELETE FROM b; END";
        let text = format!(
            "-- one; two\nSELECT 'a;''b', \"c;\", `d;`, [e;] /* ; */ ;;\n ; \n{trigger} ;
SELECT 4 - 3 / 2 -- last;\n"
        );
        let expected = [
            ("SELECT 'a;''b', \"c;\", `d;`, [e;] /* ; */".to_owned(), 2),
            (trigger.to_owned(), 4),
            ("SELECT 4 - 3 / 2 -- last;".to_owned(), 7),
        ];

        for size in 1..text.len() {
            assert_eq!(split(&text, size), expected, "{size}");
        }
        assert_eq!(split(" ; -- nothing", 99), []);
        assert_eq!(split("SELECT 'open; x", 99).len(), 1);
        let explained = "EXPLAIN QUERY PLAN CREATE TRIGGER t DELETE ON a BEGIN SELECT 1; END";
        assert_eq!(split(explained, 99).len(), 1);
    }

    #[test]
    fn agrees_with_the_editor_of_the_interface() {
        let cases = include_str!("split-cases.json");
        let cases: Vec<serde_json::Value> = serde_json::from_str(cases).unwrap();
        for case in cases {
            let found = split(case["sql"].as_str().unwrap(), 3);
            let texts: Vec<_> = found.into_iter().map(|(text, _)| text).collect();
            assert_eq!(serde_json::json!(texts), case["statements"], "{case}");
        }
    }

    #[test]
    fn refuses_text_that_is_not_utf8() {
        let mut splitter = Splitter::new();
        splitter.push(b"SELECT 1;\nSELECT '\xff';");
        assert_eq!(splitter.next().unwrap().sql().unwrap(), "SELECT 1");
        let message = splitter.next().unwrap().sql().unwrap_err().message;
        assert_eq!(message.unwrap(), "line 2: the text is not UTF-8");
    }
}
