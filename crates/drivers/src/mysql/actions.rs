use std::collections::BTreeSet;

use ig_core::{
    ActionKind, ActionResult, ActionResults, AppError, ErrorCode, TableAction, TableKind,
};
use mysql_async::Value;

use super::{
    browse, create::foreign_key_definition, errors::refused, pool::Connection, value::quote,
};
use crate::common::{refusal, same_result};

const BLOCKED_BY: &str = "Table '";
const LOST_KEYS: &str = "These foreign keys were removed and could not be put back. To add them \
    again, run:";
const REFERENCES: &str = "\
SELECT DISTINCT TABLE_SCHEMA, TABLE_NAME, CONSTRAINT_NAME, REFERENCED_TABLE_NAME
FROM information_schema.KEY_COLUMN_USAGE
WHERE REFERENCED_TABLE_SCHEMA = ?";

struct Target {
    database: String,
    table: String,
    kind: TableKind,
}

struct Reference {
    database: String,
    table: String,
    name: String,
    referenced: String,
}

pub async fn change(
    client: &mut Connection,
    database: &str,
    action: &TableAction,
) -> Result<ActionResults, AppError> {
    let mut targets = find(client, database, &action.tables).await?;
    let references = references(client, database).await?;
    let includes = |targets: &[Target], database: &str, table: &str| {
        targets
            .iter()
            .any(|target| target.database == database && target.table == table)
    };
    let outside: Vec<_> = references
        .iter()
        .filter(|key| {
            includes(&targets, database, &key.referenced)
                && !includes(&targets, &key.database, &key.table)
        })
        .collect();
    let mut dropped_keys = Vec::new();
    if action.cascade && action.action == ActionKind::Drop {
        dropped_keys = outside;
    } else if action.cascade {
        add_referencing_tables(&mut targets, &references, database);
    } else if let Some(key) = outside.first() {
        let (referenced, table, name) = (&key.referenced, &key.table, &key.name);
        let message = format!("Table '{referenced}' is referenced by '{table}' ({name})");
        return Ok(same_result(action, Some(&message)));
    }

    client
        .run("SET @checks = @@foreign_key_checks, foreign_key_checks = 0")
        .await?;
    let mut removed = Vec::new();
    for key in &dropped_keys {
        if let Err(error) = remove(client, key, &mut removed).await {
            let error = put_back(client, &removed, |_| true, error).await;
            let message = refusal(error)?;
            client.run("SET foreign_key_checks = @checks").await?;
            return Ok(same_result(action, Some(&message)));
        }
    }
    let children = children(&targets, &references, database);
    let mut errors: Vec<Option<String>> = vec![None; targets.len()];
    for index in children_first(&children) {
        let target = &targets[index];
        let failed = children[index]
            .iter()
            .find_map(|&child| Some((&targets[child].table, errors[child].as_ref()?)));
        let error = match failed {
            Some((_, error)) if error.starts_with(BLOCKED_BY) => refused(error),
            Some((table, error)) => refused(format!("{BLOCKED_BY}{table}': {error}")),
            None => {
                let path = format!("{}.{}", quote(&target.database), quote(&target.table));
                let statement = match (action.action, target.kind) {
                    (ActionKind::Drop, TableKind::View) => format!("DROP VIEW {path}"),
                    (ActionKind::Drop, _) => format!("DROP TABLE {path}"),
                    _ => format!("TRUNCATE TABLE {path}"),
                };
                match client.run(&statement).await {
                    Ok(()) => continue,
                    Err(error) => error,
                }
            }
        };
        let is_kept = |referenced: &str| referenced == target.table;
        let error = put_back(client, &removed, is_kept, error).await;
        errors[index] = Some(refusal(error)?);
    }
    client.run("SET foreign_key_checks = @checks").await?;
    let results = action.tables.iter().zip(errors);
    Ok(ActionResults {
        results: results
            .map(|(table, error)| ActionResult {
                table: table.clone(),
                error,
            })
            .collect(),
    })
}

struct Removed {
    referenced: String,
    statement: String,
}

async fn remove(
    client: &mut Connection,
    key: &Reference,
    removed: &mut Vec<Removed>,
) -> Result<(), AppError> {
    let table = format!("{}.{}", quote(&key.database), quote(&key.table));
    let shown = client.show(&format!("SHOW CREATE TABLE {table}")).await?;
    let created = shown.get("create table");
    let definition = created.and_then(|created| foreign_key_definition(created, &key.name));
    let definition = definition.ok_or(ErrorCode::Unexpected)?;
    let name = quote(&key.name);
    client
        .run(&format!("ALTER TABLE {table} DROP FOREIGN KEY {name}"))
        .await?;
    removed.push(Removed {
        referenced: key.referenced.clone(),
        statement: format!("ALTER TABLE {table} ADD {definition};"),
    });
    Ok(())
}

async fn put_back(
    client: &mut Connection,
    removed: &[Removed],
    is_kept: impl Fn(&str) -> bool,
    error: AppError,
) -> AppError {
    let mut lost = Vec::new();
    for key in removed.iter().filter(|key| is_kept(&key.referenced)) {
        if client.run(&key.statement).await.is_err() {
            lost.push(key.statement.as_str());
        }
    }
    if lost.is_empty() {
        return error;
    }
    let reason = error.message.as_deref().unwrap_or_default();
    let message = format!("{reason}\n{LOST_KEYS}\n{}", lost.join("\n"));
    AppError {
        message: Some(message.trim_start().to_owned()),
        ..error
    }
}

fn children(targets: &[Target], references: &[Reference], database: &str) -> Vec<Vec<usize>> {
    let positions = targets.iter().map(|parent| {
        let is_child = |child: &Target| {
            references.iter().any(|key| {
                parent.database == database
                    && key.referenced == parent.table
                    && key.database == child.database
                    && key.table == child.table
            })
        };
        let children = targets.iter().enumerate();
        children
            .filter(|(_, child)| !std::ptr::eq(*child, parent) && is_child(child))
            .map(|(index, _)| index)
            .collect()
    });
    positions.collect()
}

fn children_first(children: &[Vec<usize>]) -> Vec<usize> {
    let mut order = Vec::new();
    let mut is_seen = vec![false; children.len()];
    for start in 0..children.len() {
        let mut path = vec![(start, false)];
        while let Some((index, is_done)) = path.pop() {
            if is_done {
                order.push(index);
            } else if !std::mem::replace(&mut is_seen[index], true) {
                path.push((index, true));
                path.extend(children[index].iter().map(|&child| (child, false)));
            }
        }
    }
    order
}

fn add_referencing_tables(targets: &mut Vec<Target>, references: &[Reference], database: &str) {
    let mut known: BTreeSet<_> = targets
        .iter()
        .map(|target| (target.database.clone(), target.table.clone()))
        .collect();
    let mut index = 0;
    while index < targets.len() {
        if targets[index].database == database {
            let table = targets[index].table.clone();
            for reference in references.iter().filter(|r| r.referenced == table) {
                if known.insert((reference.database.clone(), reference.table.clone())) {
                    targets.push(Target {
                        database: reference.database.clone(),
                        table: reference.table.clone(),
                        kind: TableKind::Table,
                    });
                }
            }
        }
        index += 1;
    }
}

pub async fn maintain(
    client: &mut Connection,
    database: &str,
    action: &TableAction,
) -> Result<ActionResults, AppError> {
    let targets = find(client, database, &action.tables).await?;
    let command = match action.action {
        ActionKind::Vacuum => "OPTIMIZE",
        _ => "ANALYZE",
    };
    let mut results = Vec::new();
    for target in targets {
        let path = format!("{}.{}", quote(database), quote(&target.table));
        let statement = format!("{command} TABLE {path}");
        let error = match client.query_named(&statement, Vec::new()).await {
            Ok(messages) => messages.into_iter().find_map(|mut message| {
                let kind = message.get("msg_type")?.to_ascii_lowercase();
                (kind == "error" || kind == "warning").then(|| message.remove("msg_text"))?
            }),
            Err(error) => Some(refusal(error)?),
        };
        results.push(ActionResult {
            table: target.table,
            error,
        });
    }
    Ok(ActionResults { results })
}

async fn references(client: &mut Connection, database: &str) -> Result<Vec<Reference>, AppError> {
    let rows = client
        .query::<4>(REFERENCES, vec![Value::from(database)])
        .await?;
    let references = rows.into_iter().filter_map(|row| {
        let [database, table, name, referenced] = row;
        Some(Reference {
            database: database?,
            table: table?,
            name: name?,
            referenced: referenced?,
        })
    });
    Ok(references.collect())
}

async fn find(
    client: &mut Connection,
    database: &str,
    tables: &[String],
) -> Result<Vec<Target>, AppError> {
    if tables.is_empty() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let known = browse::tables(client, database).await?;
    let targets = tables.iter().map(|name| {
        let table = known.iter().find(|table| table.name == *name);
        let table = table.ok_or_else(|| AppError::with_message(ErrorCode::TableNotFound, name))?;
        Ok(Target {
            database: database.to_owned(),
            table: name.clone(),
            kind: table.kind,
        })
    });
    targets.collect()
}
