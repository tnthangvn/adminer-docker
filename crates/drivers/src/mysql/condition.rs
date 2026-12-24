use ig_core::{AppError, ColumnKind, ErrorCode, Filter, FilterOp, RowKey};
use mysql_async::Value;

use super::{
    column::{TableColumn, folded},
    relation::Relation,
    value::written,
};
use crate::common::{escape_pattern, required, split_list};

const ESCAPE: char = '!';

pub enum Values<'a> {
    Bound(&'a mut Vec<Value>),
    Written,
}

impl Values<'_> {
    pub fn add(&mut self, value: Value) -> String {
        match self {
            Self::Bound(values) => {
                values.push(value);
                "?".to_owned()
            }
            Self::Written => written(&value),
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
        .map(|filter| match &filter.column {
            Some(name) => on_column(relation.column(name)?, filter, &mut values),
            None => on_any_column(relation, filter, &mut values),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(if conditions.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conditions.join(" AND "))
    })
}

fn on_column(
    column: &TableColumn,
    filter: &Filter,
    values: &mut Values<'_>,
) -> Result<String, AppError> {
    let (test, may_lack) = match filter.op {
        FilterOp::IsNull => return Ok(format!("{} IS NULL", column.identifier)),
        FilterOp::IsNotNull => return Ok(format!("{} IS NOT NULL", column.identifier)),
        FilterOp::Contains | FilterOp::NotContains | FilterOp::StartsWith => {
            return matches_pattern(&column.folded_text(), filter, values);
        }
        FilterOp::Matches | FilterOp::NotMatches => return matches_regex(column, filter, values),
        FilterOp::In | FilterOp::NotIn => {
            let items = list(filter)?;
            let bound = items
                .iter()
                .map(|item| column.bind_compared(item, values))
                .collect::<Result<Vec<_>, _>>()?;
            (
                format!("({})", bound.join(", ")),
                items.iter().any(|item| column.may_lack(item)),
            )
        }
        _ => {
            let text = required(filter)?;
            (column.bind_compared(text, values)?, column.may_lack(text))
        }
    };
    let test = format!("{} {} {test}", column.operand(), symbol(filter.op));
    Ok(if may_lack && filter.op.is_negative() {
        let name = &column.identifier;
        format!("({name} IS NOT NULL AND COALESCE({test}, TRUE))")
    } else {
        test
    })
}

fn on_any_column(
    relation: &Relation,
    filter: &Filter,
    values: &mut Values<'_>,
) -> Result<String, AppError> {
    let searches_text = !matches!(filter.op, FilterOp::IsNull | FilterOp::IsNotNull);
    let columns = relation
        .columns
        .iter()
        .filter(|column| !searches_text || column.column.kind != ColumnKind::Binary);
    let mut tests = Vec::new();
    for column in columns {
        let text = format!("CONVERT({} USING utf8mb4)", column.text());
        tests.push(match filter.op {
            FilterOp::IsNull | FilterOp::IsNotNull => on_column(column, filter, values)?,
            FilterOp::Contains | FilterOp::NotContains | FilterOp::StartsWith => {
                matches_pattern(&column.folded_text(), filter, values)?
            }
            FilterOp::Matches | FilterOp::NotMatches => matches_regex(column, filter, values)?,
            FilterOp::In | FilterOp::NotIn => {
                let items = list(filter)?.into_iter();
                let items: Vec<_> = items.map(|item| values.add(Value::from(item))).collect();
                format!("{text} {} ({})", symbol(filter.op), items.join(", "))
            }
            FilterOp::Ne => {
                let value = values.add(Value::from(required(filter)?));
                format!("NOT ({text} <=> {value})")
            }
            op => {
                let value = values.add(Value::from(required(filter)?));
                format!("{text} {} {value}", symbol(op))
            }
        });
    }
    let joiner = if filter.op.is_negative() {
        " AND "
    } else {
        " OR "
    };
    Ok(if tests.is_empty() {
        "FALSE".to_owned()
    } else {
        format!("({})", tests.join(joiner))
    })
}

fn symbol(op: FilterOp) -> &'static str {
    match op {
        FilterOp::Ne => "<>",
        FilterOp::Lt => "<",
        FilterOp::Le => "<=",
        FilterOp::Gt => ">",
        FilterOp::Ge => ">=",
        FilterOp::In => "IN",
        FilterOp::NotIn => "NOT IN",
        FilterOp::Contains | FilterOp::StartsWith => "LIKE",
        FilterOp::NotContains => "NOT LIKE",
        FilterOp::Matches => "REGEXP",
        FilterOp::NotMatches => "NOT REGEXP",
        FilterOp::IsNull => "IS",
        FilterOp::IsNotNull => "IS NOT",
        FilterOp::Eq => "=",
    }
}

fn matches_regex(
    column: &TableColumn,
    filter: &Filter,
    values: &mut Values<'_>,
) -> Result<String, AppError> {
    let regex = required(filter)?;
    let text = column.regex_operand(regex);
    let value = values.add(Value::from(regex));
    Ok(format!("{text} {} {value}", symbol(filter.op)))
}

fn list(filter: &Filter) -> Result<Vec<String>, AppError> {
    let items = split_list(required(filter)?);
    if items.is_empty() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    Ok(items)
}

fn matches_pattern(
    text: &str,
    filter: &Filter,
    values: &mut Values<'_>,
) -> Result<String, AppError> {
    let start = if filter.op == FilterOp::StartsWith {
        ""
    } else {
        "%"
    };
    let pattern = format!("{start}{}%", escape_pattern(required(filter)?, ESCAPE));
    let pattern = values.add(Value::from(pattern));
    Ok(like(text, symbol(filter.op), &pattern))
}

fn like(text: &str, symbol: &str, pattern: &str) -> String {
    format!("{text} {symbol} {} ESCAPE '{ESCAPE}'", folded(pattern))
}

pub fn contains(column: &TableColumn, text: &str) -> (String, Value) {
    let pattern = format!("%{}%", escape_pattern(text, ESCAPE));
    (
        like(&column.folded_text(), "LIKE", "?"),
        Value::from(pattern),
    )
}

pub fn where_keys(
    relation: &Relation,
    keys: &[RowKey],
    values: &mut Vec<Value>,
) -> Result<String, AppError> {
    let columns = relation.key_columns()?;
    if columns.is_empty() {
        return Err(ErrorCode::RowNoKey.into());
    }
    if keys.is_empty() || keys.iter().any(|key| key.0.len() != columns.len()) {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let mut rows = Vec::new();
    for key in keys {
        let mut tests = Vec::new();
        for column in &columns {
            let text = key.0.get(&column.column.name);
            let text = text.ok_or(ErrorCode::RequestInvalid)?;
            tests.push(match text {
                Some(text) => {
                    let value = column.bind_compared(text, &mut Values::Bound(values))?;
                    format!("{} = {value}", column.operand())
                }
                None => format!("{} IS NULL", column.identifier),
            });
        }
        rows.push(tests.join(" AND "));
    }
    Ok(format!(" WHERE ({})", rows.join(") OR (")))
}
