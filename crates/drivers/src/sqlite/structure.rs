use ig_core::{
    AppError, ForeignKey, Identity, Structure, StructureColumn, TableCheck, TableIndex, TableKind,
    TableReference, TableTrigger,
};
use rusqlite::Connection;

use super::{
    SCHEMA,
    definition::{
        ColumnDefinition, ConstraintKind, Definition, index_columns, terminated, view_query,
    },
    errors::from_sqlite,
    relation::{Relation, actual_table, definitions, referenced_columns},
};

const INDEXES: &str = "\
SELECT i.name, i.\"unique\", i.partial, m.sql
FROM pragma_index_list(?1) i
JOIN sqlite_schema m ON m.type = 'index' AND m.name = i.name
WHERE i.origin = 'c'
ORDER BY i.name";

const INDEX_COLUMNS: &str = "\
SELECT name, \"desc\", coll FROM pragma_index_xinfo(?1) WHERE key ORDER BY seqno";

const TRIGGERS: &str = "\
SELECT name, sql FROM sqlite_schema WHERE type = 'trigger' AND tbl_name = ?1 COLLATE NOCASE
ORDER BY name";

pub struct CreatedIndex {
    pub index: TableIndex,
    pub is_plain: bool,
}

pub fn read(connection: &Connection, table: &str) -> Result<Structure, AppError> {
    let relation = Relation::find(connection, table)?;
    let created = created_indexes(connection, &relation)?;
    let triggers = triggers(connection, table)?;
    let create_sql = statements(&relation, &created, &triggers);
    let own = own_parts(connection, &relation)?;
    let mut indexes = own.indexes;
    indexes.extend(created.into_iter().map(|created| created.index));
    indexes.sort_by(|a, b| (!a.primary, &a.name).cmp(&(!b.primary, &b.name)));
    Ok(Structure {
        kind: relation.kind,
        comment: None,
        indexes,
        foreign_keys: own.foreign_keys,
        referenced_by: referenced_by(connection, table)?,
        checks: own.checks,
        triggers,
        partition_key: None,
        partitions: Vec::new(),
        view_definition: match relation.kind {
            TableKind::View => view_query(&relation.sql).map(str::to_owned),
            _ => None,
        },
        create_sql,
        columns: columns(relation),
    })
}

fn columns(relation: Relation) -> Vec<StructureColumn> {
    let definition = relation.definition;
    let is_identity = |name: &str| {
        let key = definition.as_ref().and_then(Definition::primary_key);
        key.is_some_and(|key| key.autoincrement && key.columns == [name])
    };
    let read = |column: super::relation::TableColumn| {
        let written = definition.as_ref().and_then(|definition| {
            let mut columns = definition.columns.iter();
            columns.find(|written| written.name == column.column.name)
        });
        let generated = written.and_then(ColumnDefinition::generated_expression);
        StructureColumn {
            default: column.default.or_else(|| generated.map(str::to_owned)),
            collation: written.and_then(|c| c.collation().map(str::to_owned)),
            identity: is_identity(&column.column.name).then_some(Identity::ByDefault),
            column: column.column,
        }
    };
    relation.columns.into_iter().map(read).collect()
}

struct OwnParts {
    indexes: Vec<TableIndex>,
    foreign_keys: Vec<ForeignKey>,
    checks: Vec<TableCheck>,
}

fn own_parts(connection: &Connection, relation: &Relation) -> Result<OwnParts, AppError> {
    let mut parts = OwnParts {
        indexes: Vec::new(),
        foreign_keys: Vec::new(),
        checks: Vec::new(),
    };
    let Some(definition) = &relation.definition else {
        return Ok(parts);
    };
    for (name, constraint) in definition.named_constraints(&relation.name) {
        let definition = constraint.text.clone();
        match &constraint.kind {
            ConstraintKind::PrimaryKey(key) | ConstraintKind::Unique(key) => {
                parts.indexes.push(TableIndex {
                    name,
                    columns: key.columns.clone(),
                    unique: true,
                    primary: matches!(constraint.kind, ConstraintKind::PrimaryKey(_)),
                    method: "btree".to_owned(),
                    definition,
                });
            }
            ConstraintKind::ForeignKey(key) => parts.foreign_keys.push(ForeignKey {
                name,
                columns: key.columns.clone(),
                referenced_schema: SCHEMA.to_owned(),
                referenced_table: actual_table(connection, &key.table)?,
                referenced_columns: referenced_columns(connection, key)?,
                on_update: key.on_update.clone(),
                on_delete: key.on_delete.clone(),
            }),
            _ => parts.checks.push(TableCheck { name, definition }),
        }
    }
    parts.foreign_keys.sort_by(|a, b| a.name.cmp(&b.name));
    parts.checks.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(parts)
}

pub fn created_indexes(
    connection: &Connection,
    relation: &Relation,
) -> Result<Vec<CreatedIndex>, AppError> {
    let mut statement = connection.prepare(INDEXES).map_err(from_sqlite)?;
    let found = statement
        .query_map([&relation.name], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, bool>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(from_sqlite)?;
    let mut indexes = Vec::new();
    for (name, unique, is_partial, definition) in found {
        let mut statement = connection.prepare(INDEX_COLUMNS).map_err(from_sqlite)?;
        let parts = statement
            .query_map([&name], |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
            .map_err(from_sqlite)?;
        let written = index_columns(&definition).unwrap_or_default();
        let mut is_plain = !is_partial;
        let mut columns = Vec::new();
        for (index, (column, is_descending, collation)) in parts.into_iter().enumerate() {
            is_plain &= !is_descending
                && column
                    .as_deref()
                    .is_some_and(|column| has_collation(relation, column, &collation));
            columns.extend(column.or_else(|| written.get(index).cloned()));
        }
        indexes.push(CreatedIndex {
            is_plain,
            index: TableIndex {
                name,
                columns,
                unique,
                primary: false,
                method: "btree".to_owned(),
                definition,
            },
        });
    }
    Ok(indexes)
}

fn has_collation(relation: &Relation, column: &str, collation: &str) -> bool {
    let definition = relation.definition.as_ref();
    let mut columns = definition.iter().flat_map(|definition| &definition.columns);
    let usual = columns
        .find(|written| written.name == column)
        .and_then(ColumnDefinition::collation);
    usual.unwrap_or("BINARY").eq_ignore_ascii_case(collation)
}

fn triggers(connection: &Connection, table: &str) -> Result<Vec<TableTrigger>, AppError> {
    let mut statement = connection.prepare(TRIGGERS).map_err(from_sqlite)?;
    statement
        .query_map([table], |row| {
            Ok(TableTrigger {
                name: row.get(0)?,
                definition: row.get(1)?,
            })
        })
        .and_then(Iterator::collect)
        .map_err(from_sqlite)
}

fn referenced_by(connection: &Connection, table: &str) -> Result<Vec<TableReference>, AppError> {
    let mut references = Vec::new();
    for (name, definition) in definitions(connection)? {
        for (key_name, constraint) in definition.named_constraints(&name) {
            if let ConstraintKind::ForeignKey(key) = &constraint.kind
                && key.table.eq_ignore_ascii_case(table)
            {
                references.push(TableReference {
                    schema: SCHEMA.to_owned(),
                    table: name.clone(),
                    name: key_name,
                    columns: key.columns.clone(),
                    referenced_columns: referenced_columns(connection, key)?,
                });
            }
        }
    }
    references.sort_by(|a, b| (&a.table, &a.name).cmp(&(&b.table, &b.name)));
    Ok(references)
}

fn statements(relation: &Relation, indexes: &[CreatedIndex], triggers: &[TableTrigger]) -> String {
    let indexes = indexes.iter().map(|created| &created.index.definition);
    let triggers = triggers.iter().map(|trigger| &trigger.definition);
    let statements: Vec<_> = [&relation.sql]
        .into_iter()
        .chain(indexes)
        .chain(triggers)
        .map(|sql| terminated(sql))
        .collect();
    statements.join("\n\n")
}
