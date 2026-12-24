use ig_core::{
    ActionKind, ActionResult, ActionResults, AppError, ErrorCode, TableAction, TableKind,
};
use tokio_postgres::{Client, error::DbError, types::Type};

use super::{
    browse::{collect, table_kind},
    errors::while_querying,
    pool::Lease,
};

const TARGETS: &str = "\
SELECT c.relname, c.relkind, quote_ident(n.nspname) || '.' || quote_ident(c.relname) AS path
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname = $1 AND c.relname = ANY ($2) AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
ORDER BY c.oid DESC";

struct Target {
    name: String,
    kind: TableKind,
    path: String,
}

pub async fn change(
    client: &Client,
    schema: &str,
    action: &TableAction,
) -> Result<ActionResults, AppError> {
    let targets = find(client, schema, &action.tables).await?;
    let cascade = if action.cascade { " CASCADE" } else { "" };
    let statement = if action.action == ActionKind::Drop {
        drop_statement(&targets, cascade)
    } else {
        let paths: Vec<_> = targets.iter().map(|t| t.path.as_str()).collect();
        format!("TRUNCATE {}{cascade}", paths.join(", "))
    };
    client.batch_execute(&statement).await.map_err(|error| {
        let detail = error.as_db_error().and_then(DbError::detail);
        let mut refused = while_querying(&error);
        if let (Some(message), Some(detail)) = (&mut refused.message, detail) {
            message.push('\n');
            message.push_str(detail);
        }
        refused
    })?;
    Ok(same_result(action, None))
}

pub fn same_result(action: &TableAction, error: Option<&str>) -> ActionResults {
    let results = action.tables.iter().map(|table| ActionResult {
        table: table.clone(),
        error: error.map(str::to_owned),
    });
    ActionResults {
        results: results.collect(),
    }
}

pub async fn maintain(
    lease: &Lease,
    schema: &str,
    action: &TableAction,
) -> Result<ActionResults, AppError> {
    let targets = find(lease, schema, &action.tables).await?;
    let command = match action.action {
        ActionKind::Vacuum => "VACUUM",
        _ => "ANALYZE",
    };
    let mut results = Vec::new();
    for table in &action.tables {
        let target = targets
            .iter()
            .find(|target| target.name == *table)
            .ok_or(ErrorCode::TableNotFound)?;
        lease.take_warning();
        let done = lease
            .batch_execute(&format!("{command} {}", target.path))
            .await
            .map_err(|error| while_querying(&error));
        let error = match done {
            Ok(()) => lease.take_warning(),
            Err(error) => Some(refusal(error)?),
        };
        results.push(ActionResult {
            table: table.clone(),
            error,
        });
    }
    Ok(ActionResults { results })
}

pub fn refusal(error: AppError) -> Result<String, AppError> {
    match error {
        AppError {
            code: ErrorCode::QueryFailed,
            message: Some(message),
            ..
        } => Ok(message),
        error => Err(error),
    }
}

async fn find(client: &Client, schema: &str, tables: &[String]) -> Result<Vec<Target>, AppError> {
    if tables.is_empty() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let rows = client
        .query_typed(
            TARGETS,
            &[(&schema, Type::TEXT), (&tables, Type::TEXT_ARRAY)],
        )
        .await
        .map_err(|error| while_querying(&error))?;
    let targets = collect(&rows, |row| {
        Ok(Target {
            name: row.try_get("relname")?,
            kind: table_kind(row.try_get("relkind")?),
            path: row.try_get("path")?,
        })
    })?;
    let missing = tables
        .iter()
        .find(|table| targets.iter().all(|target| target.name != **table));
    match missing {
        Some(table) => Err(AppError::with_message(ErrorCode::TableNotFound, table)),
        None => Ok(targets),
    }
}

fn drop_statement(targets: &[Target], cascade: &str) -> String {
    let mut statements = Vec::new();
    let mut tables = Vec::new();
    for target in targets {
        let kind = match target.kind {
            TableKind::View => "VIEW",
            TableKind::MaterializedView => "MATERIALIZED VIEW",
            TableKind::ForeignTable => "FOREIGN TABLE",
            TableKind::Table | TableKind::PartitionedTable => {
                tables.push(target.path.as_str());
                continue;
            }
        };
        statements.push(format!("DROP {kind} IF EXISTS {}{cascade}", target.path));
    }
    if !tables.is_empty() {
        let tables = tables.join(", ");
        statements.push(format!("DROP TABLE IF EXISTS {tables}{cascade}"));
    }
    statements.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_what_depends_on_tables_first() {
        let target = |path: &str, kind| Target {
            name: String::new(),
            kind,
            path: path.to_owned(),
        };
        let targets = [
            target("s.a", TableKind::Table),
            target("s.v", TableKind::View),
            target("s.m", TableKind::MaterializedView),
            target("s.b", TableKind::PartitionedTable),
            target("s.f", TableKind::ForeignTable),
        ];

        assert_eq!(
            drop_statement(&targets, " CASCADE"),
            "DROP VIEW IF EXISTS s.v CASCADE; \
            DROP MATERIALIZED VIEW IF EXISTS s.m CASCADE; \
            DROP FOREIGN TABLE IF EXISTS s.f CASCADE; \
            DROP TABLE IF EXISTS s.a, s.b CASCADE"
        );
    }
}
