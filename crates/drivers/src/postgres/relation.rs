use ig_core::{AppError, ErrorCode, TableColumns, TableKind, TablePath};
use tokio_postgres::{Client, types::Type};

use super::{
    browse::table_kind,
    column::{TableColumn, columns},
    errors::while_querying,
};

const RELATION: &str = "\
SELECT c.oid, c.relkind,
    quote_ident(n.nspname) || '.' || quote_ident(c.relname) AS path,
    obj_description(c.oid, 'pg_class') AS comment,
    ARRAY(
        SELECT a.attname::text
        FROM (
            SELECT i.indrelid, i.indkey, i.indnkeyatts
            FROM pg_index i
            WHERE i.indrelid = c.oid AND i.indisunique AND i.indisvalid AND i.indpred IS NULL
                AND (i.indimmediate OR i.indisprimary)
                AND NOT EXISTS (
                    SELECT
                    FROM unnest(i.indkey) WITH ORDINALITY AS k (attnum, position)
                    LEFT JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.attnum
                    WHERE k.position <= i.indnkeyatts AND a.attnotnull IS NOT TRUE
                )
            ORDER BY i.indisprimary DESC, i.indnkeyatts, i.indexrelid
            LIMIT 1
        ) i
        CROSS JOIN LATERAL unnest(i.indkey) WITH ORDINALITY AS k (attnum, position)
        JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = k.attnum
        WHERE k.position <= i.indnkeyatts
        ORDER BY k.position
    ) AS row_key
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname = $1 AND c.relname = $2 AND c.relkind IN ('r', 'p', 'v', 'm', 'f')";

pub struct Relation {
    pub path: String,
    pub columns: Vec<TableColumn>,
    kind: TableKind,
    comment: Option<String>,
    row_key: Vec<String>,
}

impl Relation {
    pub async fn find(client: &Client, table: TablePath<'_>) -> Result<Self, AppError> {
        let row = client
            .query_typed_opt(
                RELATION,
                &[(&table.schema, Type::TEXT), (&table.table, Type::TEXT)],
            )
            .await
            .map_err(|error| while_querying(&error))?
            .ok_or(ErrorCode::TableNotFound)?;
        Ok(Self {
            columns: columns(client, row.get("oid")).await?,
            path: row.get("path"),
            kind: table_kind(row.get("relkind")),
            comment: row.get("comment"),
            row_key: row.get("row_key"),
        })
    }

    pub fn column(&self, name: &str) -> Result<&TableColumn, AppError> {
        self.columns
            .iter()
            .find(|column| column.column.name == name)
            .ok_or_else(|| {
                let message = format!("column \"{name}\" does not exist");
                AppError::with_message(ErrorCode::QueryFailed, message)
            })
    }

    pub fn key_columns(&self) -> Result<Vec<&TableColumn>, AppError> {
        self.row_key.iter().map(|name| self.column(name)).collect()
    }
}

impl From<Relation> for TableColumns {
    fn from(relation: Relation) -> Self {
        Self {
            kind: relation.kind,
            columns: relation.columns.into_iter().map(|c| c.column).collect(),
            row_key: relation.row_key,
            comment: relation.comment,
        }
    }
}
