use std::{fmt::Write, time::Instant};

use ig_core::{AppError, CommandReply, ErrorCode, KeyError};
use redis::{Value, cmd};

use super::{errors, link::Live};

const MAX_REPLY_BYTES: usize = 1 << 20;
const HOLDS_THE_CONNECTION: [&str; 20] = [
    "BLMOVE",
    "BLMPOP",
    "BLPOP",
    "BRPOP",
    "BRPOPLPUSH",
    "BZMPOP",
    "BZPOPMAX",
    "BZPOPMIN",
    "MONITOR",
    "PSUBSCRIBE",
    "PSYNC",
    "PUNSUBSCRIBE",
    "REPLCONF",
    "SSUBSCRIBE",
    "SUBSCRIBE",
    "SUNSUBSCRIBE",
    "SYNC",
    "UNSUBSCRIBE",
    "WAIT",
    "WAITAOF",
];
const CHANGES_THE_SESSION: [&str; 10] = [
    "AUTH", "DISCARD", "EXEC", "HELLO", "MULTI", "QUIT", "RESET", "SELECT", "UNWATCH", "WATCH",
];

pub fn parse(command: &str) -> Result<Vec<Vec<u8>>, KeyError> {
    let words = split(command)
        .filter(|words| !words.is_empty())
        .ok_or(ErrorCode::RequestInvalid)?;
    let has = |index: usize, wanted: &str| {
        words
            .get(index)
            .is_some_and(|word| word.eq_ignore_ascii_case(wanted.as_bytes()))
    };
    let is_blocking_read = (has(0, "XREAD") || has(0, "XREADGROUP"))
        && (1..words.len())
            .take_while(|index| !has(*index, "STREAMS"))
            .any(|index| has(index, "BLOCK"));
    let is_refused = is_blocking_read
        || (has(0, "CLIENT") && has(1, "REPLY"))
        || HOLDS_THE_CONNECTION
            .iter()
            .chain(&CHANGES_THE_SESSION)
            .any(|name| has(0, name));
    if is_refused {
        let name = String::from_utf8_lossy(&words[0]).to_uppercase();
        let message = format!("{name} cannot be used here");
        return Err(AppError::with_message(ErrorCode::QueryFailed, message).into());
    }
    Ok(words)
}

pub async fn run(live: &Live, words: &[Vec<u8>]) -> Result<CommandReply, KeyError> {
    let mut command = cmd("");
    command.clear();
    for word in words {
        command.arg(word);
    }
    let started = Instant::now();
    let value: Value = live.ask(&command).await?;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let mut reply = String::new();
    match &value {
        Value::BulkString(text) if is_report(words) => {
            reply.push_str(&String::from_utf8_lossy(text));
        }
        value => print(value, "", &mut reply),
    }
    if reply.len() > MAX_REPLY_BYTES {
        reply.truncate(reply.floor_char_boundary(MAX_REPLY_BYTES));
        reply.push_str("\n…");
    }
    Ok(CommandReply { reply, elapsed_ms })
}

fn is_report(words: &[Vec<u8>]) -> bool {
    let is = |index: usize, wanted: &str| {
        words
            .get(index)
            .is_some_and(|word| word.eq_ignore_ascii_case(wanted.as_bytes()))
    };
    is(0, "INFO") || (is(0, "CLIENT") && (is(1, "LIST") || is(1, "INFO")))
}

fn split(line: &str) -> Option<Vec<Vec<u8>>> {
    let mut words = Vec::new();
    let mut rest = line.as_bytes();
    loop {
        rest = rest.trim_ascii_start();
        if rest.is_empty() {
            return Some(words);
        }
        let mut word = Vec::new();
        while let Some((&byte, after)) = rest.split_first() {
            if byte.is_ascii_whitespace() {
                break;
            }
            rest = match byte {
                b'"' => double_quoted(after, &mut word)?,
                b'\'' => single_quoted(after, &mut word)?,
                _ => {
                    word.push(byte);
                    after
                }
            };
        }
        words.push(word);
    }
}

fn double_quoted<'a>(mut rest: &'a [u8], word: &mut Vec<u8>) -> Option<&'a [u8]> {
    loop {
        rest = match rest {
            [b'"', after @ ..] => return ends_word(after),
            [b'\\', b'x', high, low, after @ ..]
                if high.is_ascii_hexdigit() && low.is_ascii_hexdigit() =>
            {
                let digits = [*high, *low];
                let digits = std::str::from_utf8(&digits).ok()?;
                word.push(u8::from_str_radix(digits, 16).ok()?);
                after
            }
            [b'\\', escaped, after @ ..] => {
                word.push(match escaped {
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b't' => b'\t',
                    b'b' => 8,
                    b'a' => 7,
                    other => *other,
                });
                after
            }
            [byte, after @ ..] => {
                word.push(*byte);
                after
            }
            [] => return None,
        };
    }
}

fn single_quoted<'a>(mut rest: &'a [u8], word: &mut Vec<u8>) -> Option<&'a [u8]> {
    loop {
        rest = match rest {
            [b'\'', after @ ..] => return ends_word(after),
            [b'\\', b'\'', after @ ..] => {
                word.push(b'\'');
                after
            }
            [byte, after @ ..] => {
                word.push(*byte);
                after
            }
            [] => return None,
        };
    }
}

fn ends_word(after: &[u8]) -> Option<&[u8]> {
    after
        .first()
        .is_none_or(u8::is_ascii_whitespace)
        .then_some(after)
}

fn print(value: &Value, indent: &str, reply: &mut String) {
    match value {
        Value::Nil => reply.push_str("(nil)"),
        Value::Okay => reply.push_str("OK"),
        Value::Int(number) => {
            let _ = write!(reply, "(integer) {number}");
        }
        Value::SimpleString(text) => reply.push_str(text),
        Value::BulkString(bytes) => quote(bytes, reply),
        Value::ServerError(error) => {
            let _ = write!(reply, "(error) {}", errors::message(error));
        }
        Value::Array(items) if items.is_empty() => reply.push_str("(empty array)"),
        Value::Array(items) => {
            let width = items.len().to_string().len();
            let nested = format!("{indent}{}", " ".repeat(width + 2));
            for (index, item) in items.iter().enumerate() {
                if reply.len() > MAX_REPLY_BYTES {
                    return;
                }
                if index > 0 {
                    let _ = write!(reply, "\n{indent}");
                }
                let _ = write!(reply, "{:>width$}) ", index + 1);
                print(item, &nested, reply);
            }
        }
        other => {
            let _ = write!(reply, "{other:?}");
        }
    }
}

fn quote(bytes: &[u8], reply: &mut String) {
    reply.push('"');
    for chunk in bytes.utf8_chunks() {
        for char in chunk.valid().chars() {
            match char {
                '"' | '\\' => reply.extend(['\\', char]),
                '\n' => reply.push_str("\\n"),
                '\r' => reply.push_str("\\r"),
                '\t' => reply.push_str("\\t"),
                char if char.is_ascii_control() => {
                    let _ = write!(reply, "\\x{:02x}", char as u32);
                }
                char => reply.push(char),
            }
        }
        for byte in chunk.invalid() {
            let _ = write!(reply, "\\x{byte:02x}");
        }
    }
    reply.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Option<Vec<Vec<u8>>> {
        split(line)
    }

    #[test]
    fn splits_like_redis_cli() {
        let cases: [(&str, &[&[u8]]); 6] = [
            ("  SET  a\tb ", &[b"SET", b"a", b"b"]),
            (r#"SET "a b" 'c d'"#, &[b"SET", b"a b", b"c d"]),
            (r#""\x41\xff\n\t\"\\" '\'\n'"#, &[b"A\xff\n\t\"\\", b"'\\n"]),
            (r#"a"b c""#, &[b"ab c"]),
            (r#"GET """#, &[b"GET", b""]),
            ("GET khoá", &[b"GET", "khoá".as_bytes()]),
        ];
        for (line, expected) in cases {
            assert_eq!(words(line).unwrap(), expected, "{line}");
        }
        for line in ["\"open", "'open", "\"a\"b", "'a'b"] {
            assert_eq!(words(line), None, "{line}");
        }
    }

    #[test]
    fn refuses_commands_that_hold_the_connection() {
        let refused = [
            "subscribe news",
            "MONITOR",
            "BLPOP a 0",
            "XREAD COUNT 1 block 0 STREAMS s $",
            "CLIENT REPLY OFF",
            "MULTI",
            "SELECT 3",
        ];
        for command in refused {
            let Err(KeyError::Other(error)) = parse(command) else {
                panic!("{command} should be refused");
            };
            assert_eq!(error.code, ErrorCode::QueryFailed);
        }
        for command in ["XREAD STREAMS block 0", "CLIENT LIST", "GET MONITOR"] {
            assert!(parse(command).is_ok(), "{command}");
        }
        assert_eq!(parse("  "), Err(ErrorCode::RequestInvalid.into()));
    }

    #[test]
    fn prints_like_redis_cli() {
        let text = |text: &str| Value::BulkString(text.into());
        let mut items = vec![Value::Array(vec![text("a\"b"), Value::Nil]), Value::Int(-2)];
        items.push(Value::BulkString(
            ["\u{1}\nViệt".as_bytes(), b"\xff"].concat(),
        ));
        items.push(Value::Array(vec![]));
        let mut reply = String::new();
        print(&Value::Array(items), "", &mut reply);

        assert_eq!(
            reply,
            "1) 1) \"a\\\"b\"\n   2) (nil)\n2) (integer) -2\n3) \"\\x01\\nViệt\\xff\"\n4) (empty array)"
        );
    }
}
