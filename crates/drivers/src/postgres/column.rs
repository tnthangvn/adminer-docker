use ig_core::{AppError, Column, ColumnKind, ColumnReference};
use tokio_postgres::{Client, types::Type};

use super::{browse::collect, errors::while_querying};

const COLUMNS: &str = "\
WITH RECURSIVE base AS (
    SELECT a.attnum, t.oid, t.typtype, t.typbasetype, t.typnotnull
    FROM pg_attribute a
    JOIN pg_type t ON t.oid = a.atttypid
    WHERE a.attrelid = $1 AND a.attnum > 0 AND NOT a.attisdropped
    UNION ALL
    SELECT b.attnum, t.oid, t.typtype, t.typbasetype, b.typnotnull OR t.typnotnull
    FROM base b
    JOIN pg_type t ON t.oid = b.typbasetype
    WHERE b.typtype = 'd'
)
SELECT a.attname,
    quote_ident(a.attname) AS identifier,
    format_type(a.atttypid, a.atttypmod) AS type_name,
    quote_ident(n.nspname) || '.' || quote_ident(t.typname) AS base_type,
    CASE
        WHEN t.typtype = 'e' THEN 'enum'
        WHEN t.typcategory = 'A' THEN 'array'
        WHEN n.nspname <> 'pg_catalog' THEN CASE t.typcategory WHEN 'S' THEN 'text' END
        ELSE t.typname
    END AS base_name,
    t.typcategory = 'G' OR t.typname IN ('json', 'xml') AS compares_as_text,
    NOT (a.attnotnull OR b.typnotnull) AS nullable,
    EXISTS (
        SELECT FROM pg_index i
        WHERE i.indrelid = a.attrelid AND i.indisprimary AND a.attnum = ANY (i.indkey)
    ) AS primary_key,
    a.atthasdef OR a.attidentity <> '' OR y.typdefault IS NOT NULL AS has_default,
    a.attgenerated <> '' OR a.attidentity = 'a' AS generated,
    col_description(a.attrelid, a.attnum) AS comment,
    CASE WHEN t.typtype = 'e' THEN ARRAY(
        SELECT e.enumlabel::text FROM pg_enum e WHERE e.enumtypid = t.oid ORDER BY e.enumsortorder
    ) END AS enum_values,
    f.nspname AS reference_schema, f.relname AS reference_table, f.attname AS reference_column
FROM pg_attribute a
JOIN pg_type y ON y.oid = a.atttypid
JOIN base b ON b.attnum = a.attnum AND b.typtype <> 'd'
JOIN pg_type t ON t.oid = b.oid
JOIN pg_namespace n ON n.oid = t.typnamespace
LEFT JOIN LATERAL (
    SELECT rn.nspname, r.relname, ra.attname
    FROM pg_constraint c
    JOIN pg_class r ON r.oid = c.confrelid
    JOIN pg_namespace rn ON rn.oid = r.relnamespace
    JOIN pg_attribute ra ON ra.attrelid = c.confrelid
        AND ra.attnum = c.confkey[array_position(c.conkey, a.attnum)]
    WHERE c.conrelid = a.attrelid AND c.contype = 'f' AND a.attnum = ANY (c.conkey)
        AND NOT EXISTS (
            SELECT FROM pg_constraint p WHERE p.oid = c.conparentid AND p.conrelid = c.conrelid
        )
    ORDER BY cardinality(c.conkey), c.conname
    LIMIT 1
) f ON true
WHERE a.attrelid = $1
ORDER BY a.attnum";

pub struct TableColumn {
    pub column: Column,
    pub identifier: String,
    pub base_type: String,
    compares_as_text: bool,
}

impl TableColumn {
    pub fn text(&self) -> String {
        match self.column.kind {
            ColumnKind::Binary => format!("(E'\\\\x' || encode({}, 'hex'))", self.identifier),
            _ => format!("{}::text", self.identifier),
        }
    }

    pub fn text_start(&self, length: u32) -> String {
        match self.column.kind {
            ColumnKind::Binary => format!(
                "left(E'\\\\x' || encode(substring({} FROM 1 FOR {length}), 'hex'), {length})",
                self.identifier
            ),
            _ => format!("left({}, {length})", self.text()),
        }
    }

    pub fn operand(&self) -> (String, &str) {
        if self.compares_as_text {
            (self.text(), "text")
        } else {
            (self.identifier.clone(), &self.base_type)
        }
    }
}

pub async fn columns(client: &Client, table: u32) -> Result<Vec<TableColumn>, AppError> {
    let rows = client
        .query_typed(COLUMNS, &[(&table, Type::OID)])
        .await
        .map_err(|error| while_querying(&error))?;
    collect(&rows, |row| {
        let schema: Option<String> = row.try_get("reference_schema")?;
        let references = match schema {
            Some(schema) => Some(ColumnReference {
                schema,
                table: row.try_get("reference_table")?,
                column: row.try_get("reference_column")?,
            }),
            None => None,
        };
        Ok(TableColumn {
            identifier: row.try_get("identifier")?,
            base_type: row.try_get("base_type")?,
            compares_as_text: row.try_get("compares_as_text")?,
            column: Column {
                name: row.try_get("attname")?,
                type_name: row.try_get("type_name")?,
                kind: column_kind(row.try_get("base_name")?),
                nullable: row.try_get("nullable")?,
                primary_key: row.try_get("primary_key")?,
                has_default: row.try_get("has_default")?,
                generated: row.try_get("generated")?,
                comment: row.try_get("comment")?,
                enum_values: row.try_get("enum_values")?,
                references,
            },
        })
    })
}

pub fn column_kind(base_name: Option<&str>) -> ColumnKind {
    match base_name.unwrap_or_default() {
        "enum" => ColumnKind::Enum,
        "array" => ColumnKind::Array,
        "text" | "varchar" | "bpchar" | "char" | "name" => ColumnKind::Text,
        "int2" | "int4" | "int8" | "numeric" | "float4" | "float8" | "oid" => ColumnKind::Number,
        "bool" => ColumnKind::Boolean,
        "date" => ColumnKind::Date,
        "time" | "timetz" => ColumnKind::Time,
        "timestamp" | "timestamptz" => ColumnKind::Timestamp,
        "json" | "jsonb" => ColumnKind::Json,
        "bytea" => ColumnKind::Binary,
        "uuid" => ColumnKind::Uuid,
        _ => ColumnKind::Other,
    }
}
