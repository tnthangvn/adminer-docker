use ig_core::{Cell, ColumnKind};
use rusqlite::types::{Value, ValueRef};

use crate::common::shorten;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Affinity {
    Integer,
    Text,
    None,
    Real,
    Numeric,
}

impl Affinity {
    pub fn of(type_name: &str, is_strict: bool) -> Self {
        let name = type_name.to_ascii_uppercase();
        let has = |parts: &[&str]| parts.iter().any(|part| name.contains(part));
        if has(&["INT"]) {
            Self::Integer
        } else if has(&["CHAR", "CLOB", "TEXT"]) {
            Self::Text
        } else if name.is_empty() || has(&["BLOB"]) || is_strict && name == "ANY" {
            Self::None
        } else if has(&["REAL", "FLOA", "DOUB"]) {
            Self::Real
        } else {
            Self::Numeric
        }
    }

    pub fn keeps_values_of(self, old: Self) -> bool {
        self == old
            || self == Self::None
            || matches!(
                (old, self),
                (Self::Integer, Self::Numeric | Self::Text) | (Self::Numeric, Self::Integer)
            )
    }
}

pub fn column_kind(type_name: &str, affinity: Affinity) -> ColumnKind {
    let name = type_name.to_ascii_lowercase();
    let base = name.split('(').next().unwrap_or_default().trim();
    match base {
        "boolean" | "bool" => ColumnKind::Boolean,
        "date" => ColumnKind::Date,
        "time" => ColumnKind::Time,
        "datetime" | "timestamp" | "timestamptz" => ColumnKind::Timestamp,
        "json" | "jsonb" => ColumnKind::Json,
        "uuid" | "guid" => ColumnKind::Uuid,
        "numeric" | "decimal" | "number" | "money" => ColumnKind::Number,
        "" => ColumnKind::Other,
        _ => match affinity {
            Affinity::Integer | Affinity::Real => ColumnKind::Number,
            Affinity::Text => ColumnKind::Text,
            Affinity::None if base.contains("blob") => ColumnKind::Binary,
            Affinity::None | Affinity::Numeric => ColumnKind::Other,
        },
    }
}

pub fn display(value: ValueRef<'_>, kind: ColumnKind, limit: usize) -> Option<Cell> {
    let text = match value {
        ValueRef::Null => return None,
        ValueRef::Integer(0) if kind == ColumnKind::Boolean => "false".to_owned(),
        ValueRef::Integer(1) if kind == ColumnKind::Boolean => "true".to_owned(),
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) => write_real(number),
        ValueRef::Text(bytes) => {
            let enough = limit.saturating_add(1).saturating_mul(4).min(bytes.len());
            String::from_utf8_lossy(&bytes[..enough]).into_owned()
        }
        ValueRef::Blob(bytes) => {
            let enough = limit.min(bytes.len());
            let end = if enough == bytes.len() { "'" } else { "" };
            format!("x'{}{end}", write_hex(&bytes[..enough]))
        }
    };
    shorten(Some(text), limit)
}

pub fn write_real(number: f64) -> String {
    format!("{number:?}")
}

pub fn write_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        for digit in [byte >> 4, byte & 15] {
            hex.extend(char::from_digit(digit.into(), 16));
        }
    }
    hex
}

pub fn read_blob(text: &str) -> Option<Value> {
    let hex = text
        .strip_prefix(['x', 'X'])?
        .strip_prefix('\'')?
        .strip_suffix('\'')?;
    let digits: Vec<_> = hex
        .chars()
        .map(|digit| digit.to_digit(16))
        .collect::<Option<_>>()?;
    let bytes = digits.chunks(2).map(|pair| match pair {
        [high, low] => u8::try_from(high * 16 + low).ok(),
        _ => None,
    });
    bytes.collect::<Option<_>>().map(Value::Blob)
}

pub fn read_number(text: &str) -> Option<Value> {
    if let Ok(number) = text.parse() {
        return Some(Value::Integer(number));
    }
    let number: f64 = text.parse().ok()?;
    number.is_finite().then_some(Value::Real(number))
}

pub fn read_written_number(text: &str) -> Option<Value> {
    read_number(text).filter(|number| match number {
        Value::Integer(number) => number.to_string() == text,
        Value::Real(number) => write_real(*number) == text,
        _ => false,
    })
}

pub fn read_infinity(text: &str) -> Option<Value> {
    match text {
        "inf" => Some(Value::Real(f64::INFINITY)),
        "-inf" => Some(Value::Real(f64::NEG_INFINITY)),
        _ => None,
    }
}

pub fn read_boolean(text: &str) -> Option<Value> {
    match text {
        "false" => Some(Value::Integer(0)),
        "true" => Some(Value::Integer(1)),
        _ => None,
    }
}

pub fn literal(value: ValueRef<'_>) -> String {
    match value {
        ValueRef::Null => "NULL".to_owned(),
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) if number == f64::INFINITY => "9e999".to_owned(),
        ValueRef::Real(number) if number == f64::NEG_INFINITY => "-9e999".to_owned(),
        ValueRef::Real(number) => write_real(number),
        ValueRef::Text(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) if !text.contains('\0') => quote_text(text),
            _ => format!("CAST(x'{}' AS TEXT)", write_hex(bytes)),
        },
        ValueRef::Blob(bytes) => format!("x'{}'", write_hex(bytes)),
    }
}

pub fn quote_text(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

pub fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_affinity_rules_of_sqlite() {
        for (type_name, expected) in [
            ("INTEGER", Affinity::Integer),
            ("tinyint(1)", Affinity::Integer),
            ("CHARINT", Affinity::Integer),
            ("varchar(20)", Affinity::Text),
            ("", Affinity::None),
            ("BLOB", Affinity::None),
            ("double precision", Affinity::Real),
            ("DECIMAL(10,2)", Affinity::Numeric),
            ("STRING", Affinity::Numeric),
            ("ANY", Affinity::Numeric),
        ] {
            assert_eq!(Affinity::of(type_name, false), expected, "{type_name}");
        }
        assert_eq!(Affinity::of("ANY", true), Affinity::None);
    }

    #[test]
    fn shows_values_and_cuts_long_ones() {
        let show = |value, limit| {
            let cell = display(value, ColumnKind::Other, limit).unwrap();
            (cell.text, cell.truncated)
        };

        assert_eq!(display(ValueRef::Null, ColumnKind::Other, 9), None);
        assert_eq!(show(ValueRef::Real(1.0), 9), ("1.0".to_owned(), false));
        assert_eq!(
            show(ValueRef::Text("đủ rồi".as_bytes()), 2),
            ("đủ".to_owned(), true)
        );
        assert_eq!(
            show(ValueRef::Text("đủ".as_bytes()), 2),
            ("đủ".to_owned(), false)
        );
        assert_eq!(
            show(ValueRef::Blob(&[0, 255]), 9),
            ("x'00ff'".to_owned(), false)
        );
        assert_eq!(
            show(ValueRef::Blob(&[0, 255]), 7),
            ("x'00ff'".to_owned(), false)
        );
        assert_eq!(show(ValueRef::Blob(&[0; 99]), 4), ("x'00".to_owned(), true));
        assert_eq!(show(ValueRef::Blob(&[]), 1), ("x".to_owned(), true));
    }

    #[test]
    fn reads_only_what_it_would_write() {
        assert_eq!(read_written_number("5"), Some(Value::Integer(5)));
        assert_eq!(read_written_number("0.1"), Some(Value::Real(0.1)));
        for text in ["", "05", "+5", "5.50", "1e5", "inf", "NaN", "5 "] {
            assert_eq!(read_written_number(text), None, "{text}");
        }
        assert_eq!(read_blob("x'00fF'"), Some(Value::Blob(vec![0, 255])));
        for text in ["", "x''0", "x'0'", "x'0g'", "'00'", "x'"] {
            assert_eq!(read_blob(text), None, "{text}");
        }
    }
}
