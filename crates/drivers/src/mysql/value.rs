use mysql_async::Value;

pub fn text(value: Value) -> Option<String> {
    match value {
        Value::NULL => None,
        Value::Bytes(bytes) => Some(match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
        }),
        Value::Int(number) => Some(number.to_string()),
        Value::UInt(number) => Some(number.to_string()),
        Value::Float(number) => Some(number.to_string()),
        Value::Double(number) => Some(number.to_string()),
        value @ (Value::Date(..) | Value::Time(..)) => {
            Some(value.as_sql(false).trim_matches('\'').to_owned())
        }
    }
}

pub fn written(value: &Value) -> String {
    match value {
        Value::Bytes(bytes) => literal(&String::from_utf8_lossy(bytes)),
        Value::Float(number) => format!("{:e}", f64::from(*number)),
        Value::Double(number) => format!("{number:e}"),
        value => value.as_sql(false),
    }
}

pub fn quote(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

pub fn literal(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('\'');
    for character in text.chars() {
        match character {
            '\'' => quoted.push_str("''"),
            '\\' => quoted.push_str(r"\\"),
            '\0' => quoted.push_str(r"\0"),
            '\n' => quoted.push_str(r"\n"),
            '\r' => quoted.push_str(r"\r"),
            character => quoted.push(character),
        }
    }
    quoted.push('\'');
    quoted
}

pub fn unquote(token: &str) -> String {
    let Some(quote) = token.chars().next().filter(|c| "'\"`".contains(*c)) else {
        return token.to_owned();
    };
    let inner = token.get(1..token.len().max(2) - 1).unwrap_or_default();
    let mut text = String::with_capacity(inner.len());
    let mut characters = inner.chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' if quote != '`' => text.extend(characters.next().map(|escaped| match escaped {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                '0' => '\0',
                'Z' => '\u{1a}',
                other => other,
            })),
            character => {
                if character == quote {
                    characters.next();
                }
                text.push(character);
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_names_and_text() {
        assert_eq!(quote("a `b`"), "`a ``b```");
        assert_eq!(literal("it's \\ a\n"), r"'it''s \\ a\n'");
        for text in ["", "it's", r"a\b", "dòng\r\nhai", "'", "`", "\""] {
            assert_eq!(unquote(&literal(text)), text);
            assert_eq!(unquote(&quote(text)), text);
        }
        assert_eq!(unquote("plain"), "plain");
    }

    #[test]
    fn writes_values_as_text() {
        assert_eq!(text(Value::NULL), None);
        assert_eq!(text(Value::Float(0.1)).as_deref(), Some("0.1"));
        assert_eq!(text(Value::Double(1.5)).as_deref(), Some("1.5"));
        assert_eq!(
            text(Value::UInt(u64::MAX)).as_deref(),
            Some("18446744073709551615")
        );
    }
}
