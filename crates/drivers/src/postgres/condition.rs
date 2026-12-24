use std::collections::BTreeSet;

use ig_core::{AppError, ColumnKind, ErrorCode, Filter, FilterOp, RowKey};
use tokio_postgres::types::{ToSql, Type};

use super::relation::Relation;

type Value = Box<dyn ToSql + Sync + Send>;

#[derive(Default)]
pub struct Params(Vec<(Value, Type)>);

impl Params {
    pub fn add(&mut self, text: Option<&str>, base_type: &str) -> String {
        self.push(Box::new(text.map(str::to_owned)), Type::TEXT);
        format!("${}::text::{base_type}", self.0.len())
    }

    pub fn as_typed(&self) -> Vec<(&(dyn ToSql + Sync), Type)> {
        self.0
            .iter()
            .map(|(value, kind)| (value.as_ref() as &(dyn ToSql + Sync), kind.clone()))
            .collect()
    }

    fn add_list(&mut self, texts: Vec<Option<String>>) -> String {
        self.push(Box::new(texts), Type::TEXT_ARRAY);
        format!("${}", self.0.len())
    }

    fn push(&mut self, value: Value, kind: Type) {
        self.0.push((value, kind));
    }
}

pub enum Values<'a> {
    Bound(&'a mut Params),
    Written,
}

impl Values<'_> {
    fn add(&mut self, text: &str, base_type: &str) -> String {
        match self {
            Self::Bound(params) => params.add(Some(text), base_type),
            Self::Written => format!("'{}'", text.replace('\'', "''")),
        }
    }
}

pub fn where_filters(
    relation: &Relation,
    filters: &[Filter],
    mut values: Values<'_>,
) -> Result<String, AppError> {
    let conditions = filters
        .iter()
        .map(|filter| condition(relation, filter, &mut values))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(if conditions.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conditions.join(" AND "))
    })
}

fn condition(
    relation: &Relation,
    filter: &Filter,
    values: &mut Values<'_>,
) -> Result<String, AppError> {
    if let Some(name) = &filter.column {
        let column = relation.column(name)?;
        let (operand, base_type) = match filter.op {
            FilterOp::IsNull | FilterOp::IsNotNull => (column.identifier.clone(), "text"),
            FilterOp::Contains | FilterOp::StartsWith => (column.text(), "text"),
            _ => column.operand(),
        };
        return Ok(format!("{operand} {}", test(filter, base_type, values)?));
    }

    let (joiner, test) = match filter.op {
        FilterOp::Ne => {
            let value = values.add(required(filter)?, "text");
            (" AND ", format!("IS DISTINCT FROM {value}"))
        }
        FilterOp::IsNotNull => (" AND ", test(filter, "text", values)?),
        _ => (" OR ", test(filter, "text", values)?),
    };
    let searches_text = !matches!(filter.op, FilterOp::IsNull | FilterOp::IsNotNull);
    let tests: Vec<_> = relation
        .columns
        .iter()
        .filter(|column| !searches_text || column.column.kind != ColumnKind::Binary)
        .map(|column| format!("{} {test}", column.text()))
        .collect();
    Ok(if tests.is_empty() {
        "false".to_owned()
    } else {
        format!("({})", tests.join(joiner))
    })
}

fn test(filter: &Filter, base_type: &str, values: &mut Values<'_>) -> Result<String, AppError> {
    let symbol = match filter.op {
        FilterOp::IsNull => return Ok("IS NULL".to_owned()),
        FilterOp::IsNotNull => return Ok("IS NOT NULL".to_owned()),
        FilterOp::Contains => {
            let pattern = contains_pattern(required(filter)?);
            return Ok(format!("ILIKE {}", values.add(&pattern, "text")));
        }
        FilterOp::StartsWith => {
            let pattern = format!("{}%", escape_pattern(required(filter)?));
            return Ok(format!("ILIKE {}", values.add(&pattern, "text")));
        }
        FilterOp::In => {
            let items = split_list(required(filter)?);
            if items.is_empty() {
                return Err(ErrorCode::RequestInvalid.into());
            }
            let items: Vec<_> = items.iter().map(|i| values.add(i, base_type)).collect();
            return Ok(format!("IN ({})", items.join(", ")));
        }
        FilterOp::Eq => "=",
        FilterOp::Ne => "<>",
        FilterOp::Lt => "<",
        FilterOp::Le => "<=",
        FilterOp::Gt => ">",
        FilterOp::Ge => ">=",
    };
    let value = values.add(required(filter)?, base_type);
    Ok(format!("{symbol} {value}"))
}

fn required(filter: &Filter) -> Result<&str, AppError> {
    let value = filter.value.as_deref();
    value.ok_or_else(|| ErrorCode::RequestInvalid.into())
}

pub fn contains_pattern(text: &str) -> String {
    format!("%{}%", escape_pattern(text))
}

fn escape_pattern(text: &str) -> String {
    text.replace('\\', r"\\")
        .replace('%', r"\%")
        .replace('_', r"\_")
}

fn split_list(text: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let mut item = String::new();
        let mut is_quoted = false;
        let mut was_quoted = false;
        let mut end = rest.len();
        let mut characters = rest.char_indices().peekable();
        while let Some((index, character)) = characters.next() {
            match character {
                '"' if is_quoted && characters.next_if(|(_, next)| *next == '"').is_some() => {
                    item.push('"');
                }
                '"' if is_quoted || item.trim().is_empty() => {
                    if !is_quoted {
                        item.clear();
                    }
                    is_quoted = !is_quoted;
                    was_quoted = true;
                }
                ',' if !is_quoted => {
                    end = index;
                    break;
                }
                _ if was_quoted && !is_quoted => {}
                _ => item.push(character),
            }
        }
        let item = if was_quoted {
            item
        } else {
            item.trim().to_owned()
        };
        if was_quoted || !item.is_empty() {
            items.push(item);
        }
        rest = rest.get(end + 1..).unwrap_or_default();
    }
    items
}

pub fn where_keys(
    relation: &Relation,
    keys: &[RowKey],
    params: &mut Params,
) -> Result<String, AppError> {
    let columns = relation.key_columns()?;
    if columns.is_empty() {
        return Err(ErrorCode::RowNoKey.into());
    }
    if keys.is_empty() || keys.iter().any(|key| key.0.len() != columns.len()) {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let mut names = Vec::new();
    let mut lists = Vec::new();
    let mut selected = Vec::new();
    for (index, column) in columns.iter().enumerate() {
        let texts = keys
            .iter()
            .map(|key| key.0.get(&column.column.name).cloned())
            .collect::<Option<Vec<_>>>()
            .ok_or(ErrorCode::RequestInvalid)?;
        names.push(format!("k{index}"));
        lists.push(params.add_list(texts));
        selected.push(format!("key.k{index}::{}", column.base_type));
    }
    let identifiers: Vec<_> = columns.iter().map(|c| c.identifier.as_str()).collect();
    Ok(format!(
        " WHERE ({}) IN (SELECT {} FROM unnest({}) AS key ({}))",
        identifiers.join(", "),
        selected.join(", "),
        lists.join(", "),
        names.join(", ")
    ))
}

pub fn count_distinct(keys: &[RowKey]) -> u64 {
    keys.iter().collect::<BTreeSet<_>>().len() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_a_list() {
        let cases: [(&str, &[&str]); 8] = [
            ("", &[]),
            (" , ,", &[]),
            ("a", &["a"]),
            (" a , b c,d ", &["a", "b c", "d"]),
            (r#""a, b", c"#, &["a, b", "c"]),
            (r#""", " x " ,"#, &["", " x "]),
            (r#""{""a"": 1}",{1"#, &[r#"{"a": 1}"#, "{1"]),
            (r#"5" pipe,6""#, &[r#"5" pipe"#, r#"6""#]),
        ];

        for (input, expected) in cases {
            assert_eq!(split_list(input), expected, "{input:?}");
        }
    }

    #[test]
    fn escapes_pattern_characters() {
        assert_eq!(contains_pattern(r"50%_\"), r"%50\%\_\\%");
    }
}
