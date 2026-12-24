use ig_core::{AppError, ColumnKind, ErrorCode, Filter, FilterOp, RowKey};
use rusqlite::types::Value;

use super::{
    connection::{CONTAINS, STARTS_WITH},
    relation::{Relation, TableColumn},
    value::{
        Affinity, literal, quote_text, read_blob, read_boolean, read_infinity, read_number,
        read_written_number,
    },
};
use crate::common::{escape_pattern, required, split_list};

pub enum Values<'a> {
    Bound(&'a mut Vec<Value>),
    Written,
}

impl Values<'_> {
    fn add(&mut self, value: Value) -> String {
        match self {
            Self::Bound(params) => bind(params, value),
            Self::Written => literal((&value).into()),
        }
    }

    fn equal_to_any(&mut self, column: &TableColumn, texts: &[&str]) -> String {
        let values: Vec<_> = texts
            .iter()
            .flat_map(|text| same_values(text, column))
            .map(|value| self.add(value))
            .collect();
        match values.as_slice() {
            [only] => format!("= {only}"),
            _ => format!("IN ({})", values.join(", ")),
        }
    }

    fn text_test(&mut self, column: &TableColumn, text: &str, starts: bool) -> String {
        let identifier = &column.identifier;
        if let Self::Bound(params) = self {
            let function = if starts { STARTS_WITH } else { CONTAINS };
            let wanted = bind(params, Value::Text(text.to_lowercase()));
            return format!("{function}({identifier}, {wanted})");
        }
        let start = if starts { "" } else { "%" };
        let pattern = quote_text(&format!("{start}{}%", escape_pattern(text, '\\')));
        format!("{identifier} LIKE {pattern} ESCAPE '\\'")
    }
}

pub fn bind(params: &mut Vec<Value>, value: Value) -> String {
    params.push(value);
    format!("?{}", params.len())
}

fn same_values(text: &str, column: &TableColumn) -> Vec<Value> {
    let number = read_written_number(text).or_else(|| read_infinity(text));
    let is_boolean = column.column.kind == ColumnKind::Boolean;
    let boolean = read_boolean(text).filter(|_| is_boolean);
    let text = || Value::Text(text.to_owned());
    let mut values = match column.affinity {
        Affinity::None => [Some(text()), number].into_iter().flatten().collect(),
        Affinity::Text => vec![text()],
        _ => vec![number.unwrap_or_else(text)],
    };
    values.extend(boolean);
    if let Value::Text(text) = &values[0] {
        values.extend(read_blob(text));
    }
    values
}

fn compared_value(text: &str, column: &TableColumn) -> Value {
    let special = match column.affinity {
        Affinity::None => read_number(text).or_else(|| read_blob(text)),
        _ if column.column.kind == ColumnKind::Boolean => read_boolean(text),
        _ => None,
    };
    special.unwrap_or_else(|| Value::Text(text.to_owned()))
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
        return test(relation.column(name)?, filter, values);
    }
    let joiner = if filter.op.is_negative() {
        " AND "
    } else {
        " OR "
    };
    let searches_text = !matches!(filter.op, FilterOp::IsNull | FilterOp::IsNotNull);
    let mut tests = Vec::new();
    for column in &relation.columns {
        if searches_text && column.column.kind == ColumnKind::Binary {
            continue;
        }
        let test = test(column, filter, values)?;
        tests.push(if filter.op == FilterOp::Ne {
            format!("({} IS NULL OR {test})", column.identifier)
        } else {
            test
        });
    }
    Ok(if tests.is_empty() {
        "false".to_owned()
    } else {
        format!("({})", tests.join(joiner))
    })
}

fn test(
    column: &TableColumn,
    filter: &Filter,
    values: &mut Values<'_>,
) -> Result<String, AppError> {
    let identifier = &column.identifier;
    let symbol = match filter.op {
        FilterOp::IsNull => return Ok(format!("{identifier} IS NULL")),
        FilterOp::IsNotNull => return Ok(format!("{identifier} IS NOT NULL")),
        FilterOp::Contains => return Ok(values.text_test(column, required(filter)?, false)),
        FilterOp::NotContains => {
            let test = values.text_test(column, required(filter)?, false);
            return Ok(format!("NOT {test}"));
        }
        FilterOp::StartsWith => return Ok(values.text_test(column, required(filter)?, true)),
        FilterOp::Matches | FilterOp::NotMatches => return Err(ErrorCode::Unsupported.into()),
        FilterOp::Eq => {
            let same = values.equal_to_any(column, &[required(filter)?]);
            return Ok(format!("{identifier} {same}"));
        }
        FilterOp::Ne => {
            let same = values.equal_to_any(column, &[required(filter)?]);
            return Ok(match same.strip_prefix("= ") {
                Some(value) => format!("{identifier} <> {value}"),
                None => format!("{identifier} NOT {same}"),
            });
        }
        FilterOp::In | FilterOp::NotIn => {
            let items = split_list(required(filter)?);
            if items.is_empty() {
                return Err(ErrorCode::RequestInvalid.into());
            }
            let items: Vec<_> = items.iter().map(String::as_str).collect();
            let test = format!("{identifier} {}", values.equal_to_any(column, &items));
            return Ok(if filter.op == FilterOp::In {
                test
            } else {
                format!("NOT {test}")
            });
        }
        FilterOp::Lt => "<",
        FilterOp::Le => "<=",
        FilterOp::Gt => ">",
        FilterOp::Ge => ">=",
    };
    let value = values.add(compared_value(required(filter)?, column));
    Ok(format!("{identifier} {symbol} {value}"))
}

pub fn where_key(
    relation: &Relation,
    key: &RowKey,
    params: &mut Vec<Value>,
) -> Result<String, AppError> {
    if relation.key.is_empty() {
        return Err(ErrorCode::RowNoKey.into());
    }
    if key.0.len() != relation.key.len() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let mut tests = Vec::new();
    for column in &relation.key {
        let text = key
            .0
            .get(&column.column.name)
            .ok_or(ErrorCode::RequestInvalid)?;
        let test = match text {
            Some(text) => Values::Bound(params).equal_to_any(column, &[text]),
            None => "IS NULL".to_owned(),
        };
        tests.push(format!("{} {test}", column.identifier));
    }
    Ok(format!(" WHERE {}", tests.join(" AND ")))
}
