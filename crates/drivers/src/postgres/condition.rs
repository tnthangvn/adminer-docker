use ig_core::{AppError, ColumnKind, ErrorCode, Filter, FilterOp, RowKey};
use tokio_postgres::types::{ToSql, Type};

use super::relation::Relation;
use crate::common::{escape_pattern, required, split_list};

type Value = Box<dyn ToSql + Sync + Send>;

#[derive(Default)]
pub struct Params(Vec<(Value, Type)>);

impl Params {
    pub fn add(&mut self, text: Option<&str>, base_type: &str) -> String {
        self.push(Box::new(text.map(str::to_owned)), Type::TEXT);
        format!("${}::text::{base_type}", self.0.len())
    }

    pub fn add_bytes(&mut self, bytes: Vec<u8>) -> String {
        self.push(Box::new(bytes), Type::BYTEA);
        format!("${}", self.0.len())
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
            FilterOp::Contains
            | FilterOp::NotContains
            | FilterOp::StartsWith
            | FilterOp::Matches
            | FilterOp::NotMatches => (column.text(), "text"),
            _ => column.operand(),
        };
        return Ok(format!("{operand} {}", test(filter, base_type, values)?));
    }

    let test = match filter.op {
        FilterOp::Ne => {
            let value = values.add(required(filter)?, "text");
            format!("IS DISTINCT FROM {value}")
        }
        _ => test(filter, "text", values)?,
    };
    let joiner = if filter.op.is_negative() {
        " AND "
    } else {
        " OR "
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
        FilterOp::Contains | FilterOp::NotContains => {
            let pattern = contains_pattern(required(filter)?);
            let pattern = values.add(&pattern, "text");
            return Ok(if filter.op == FilterOp::Contains {
                format!("ILIKE {pattern}")
            } else {
                format!("NOT ILIKE {pattern}")
            });
        }
        FilterOp::StartsWith => {
            let pattern = format!("{}%", escape_pattern(required(filter)?, '\\'));
            return Ok(format!("ILIKE {}", values.add(&pattern, "text")));
        }
        FilterOp::In | FilterOp::NotIn => {
            let items = split_list(required(filter)?);
            if items.is_empty() {
                return Err(ErrorCode::RequestInvalid.into());
            }
            let items: Vec<_> = items.iter().map(|i| values.add(i, base_type)).collect();
            let items = items.join(", ");
            return Ok(if filter.op == FilterOp::In {
                format!("IN ({items})")
            } else {
                format!("NOT IN ({items})")
            });
        }
        FilterOp::Matches => "~",
        FilterOp::NotMatches => "!~",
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

pub fn contains_pattern(text: &str) -> String {
    format!("%{}%", escape_pattern(text, '\\'))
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
