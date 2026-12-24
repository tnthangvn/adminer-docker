use std::collections::BTreeSet;

use ig_core::{
    ActionKind, ActionResult, ActionResults, AppError, ErrorCode, TableAction, TableKind,
};
use rusqlite::Connection;

use super::{
    errors::{from_sqlite, refused},
    relation::{Relation, definitions},
};
use crate::common::{refusal, same_result};

pub fn change(connection: &Connection, action: &TableAction) -> Result<ActionResults, AppError> {
    let names: BTreeSet<_> = action.tables.iter().collect();
    let targets = find(connection, names)?;
    let is_target = |name: &str| {
        let mut names = action.tables.iter();
        names.any(|target| target.eq_ignore_ascii_case(name))
    };
    for (table, definition) in definitions(connection)? {
        let mut keys = definition.foreign_keys();
        if !is_target(&table)
            && let Some((_, key)) = keys.find(|(_, key)| is_target(&key.table))
        {
            return Err(refused(format!(
                "table \"{}\" is referenced by a foreign key of table \"{table}\"",
                key.table
            )));
        }
    }
    let mut statements = vec!["PRAGMA defer_foreign_keys = ON".to_owned()];
    statements.extend(targets.iter().map(|target| {
        let command = match (action.action, target.kind) {
            (ActionKind::Drop, TableKind::View) => "DROP VIEW",
            (ActionKind::Drop, _) => "DROP TABLE",
            _ => "DELETE FROM",
        };
        format!("{command} {}", target.path)
    }));
    for statement in statements {
        connection.execute_batch(&statement).map_err(from_sqlite)?;
    }
    Ok(same_result(action, None))
}

pub fn maintain(connection: &Connection, action: &TableAction) -> Result<ActionResults, AppError> {
    let targets = find(connection, &action.tables)?;
    let run = |statement: &str| -> Result<Option<String>, AppError> {
        match connection.execute_batch(statement).map_err(from_sqlite) {
            Ok(()) => Ok(None),
            Err(error) => refusal(error).map(Some),
        }
    };
    if action.action == ActionKind::Vacuum {
        return Ok(same_result(action, run("VACUUM")?.as_deref()));
    }
    let results = targets.iter().map(|target| {
        Ok(ActionResult {
            table: target.name.clone(),
            error: run(&format!("ANALYZE {}", target.path))?,
        })
    });
    Ok(ActionResults {
        results: results.collect::<Result<_, AppError>>()?,
    })
}

fn find<'a>(
    connection: &Connection,
    tables: impl IntoIterator<Item = &'a String>,
) -> Result<Vec<Relation>, AppError> {
    let targets = tables.into_iter().map(|table| {
        Relation::find(connection, table).map_err(|error| match error.code {
            ErrorCode::TableNotFound => AppError::with_message(ErrorCode::TableNotFound, table),
            _ => error,
        })
    });
    let targets: Vec<_> = targets.collect::<Result<_, _>>()?;
    if targets.is_empty() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    Ok(targets)
}
