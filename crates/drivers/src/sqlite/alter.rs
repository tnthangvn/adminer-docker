use std::collections::{BTreeMap, HashSet};

use ig_core::{
    AppError, AppliedTableChange, ApprovedTableChange, ColumnDraft, ColumnKind, ColumnTypeGroup,
    ColumnTypes, DefaultDraft, ErrorCode, ForeignKey, ForeignKeyDraft, IndexDraft, Structure,
    StructureColumn, TableChange, TableChangePreview, TableDraft, TableIndex, TableKind,
};
use rusqlite::{Connection, OptionalExtension, config::DbConfig};

use super::{
    SCHEMA,
    browse::list,
    connection,
    definition::{
        ColumnDefinition, Constraint, ConstraintKind, Definition, ForeignKeyDefinition,
        KeyDefinition, free_name, is_type_name, rename_index,
    },
    errors::{from_sqlite, refused},
    relation::{Relation, definitions},
    structure::{self, created_indexes},
    value::{
        Affinity, column_kind, literal, quote, quote_text, read_blob, read_boolean,
        read_written_number,
    },
};
use crate::common::{REFERENCE_ACTIONS, renames};

const TYPES: &[(&str, &[&str])] = &[
    ("number", &["INTEGER", "REAL", "NUMERIC"]),
    ("text", &["TEXT"]),
    ("boolean", &["BOOLEAN"]),
    ("dateTime", &["DATE", "DATETIME", "TIME"]),
    ("json", &["JSON"]),
    ("uuid", &["UUID"]),
    ("binary", &["BLOB"]),
];

const DEFAULT_FUNCTIONS: [&str; 5] = [
    "CURRENT_TIMESTAMP",
    "CURRENT_DATE",
    "CURRENT_TIME",
    "unixepoch()",
    "lower(hex(randomblob(16)))",
];

const SCHEMA_PARTS: &str = "\
SELECT name, tbl_name, sql FROM sqlite_schema
WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'
ORDER BY CASE
    WHEN type = 'table' AND rootpage = 0 THEN 0
    WHEN type = 'table' THEN 1
    WHEN type = 'view' THEN 2
    WHEN type = 'index' THEN 3
    ELSE 4
END, rowid";

const NAME_IS_TAKEN: &str = "\
SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = ?1 COLLATE NOCASE)";

const ATTACHED_PARTS: &str = "\
SELECT sql FROM sqlite_schema
WHERE tbl_name = ?1 COLLATE NOCASE AND type IN ('index', 'trigger') AND sql IS NOT NULL
ORDER BY type, rowid";

const RUNNABLE_OBJECTS: &str = "\
SELECT l.name, l.type = 'view', EXISTS (
    SELECT 1 FROM sqlite_schema m
    WHERE m.type = 'trigger' AND m.tbl_name = l.name COLLATE NOCASE
)
FROM pragma_table_list l
WHERE l.schema = 'main' AND l.type IN ('table', 'view')
    AND l.name NOT LIKE 'sqlite\\_%' ESCAPE '\\'
ORDER BY l.name";

const UNMATCHED_ROWS: &str = "SELECT count(*) FROM pragma_foreign_key_check(?1)";

pub fn column_types() -> ColumnTypes {
    let groups = TYPES.iter().map(|(name, types)| ColumnTypeGroup {
        name: (*name).to_owned(),
        types: types.iter().map(|&name| name.to_owned()).collect(),
    });
    ColumnTypes {
        groups: groups.collect(),
        default_functions: DEFAULT_FUNCTIONS.map(str::to_owned).to_vec(),
    }
}

pub fn preview(
    connection: &Connection,
    change: &TableChange,
) -> Result<TableChangePreview, AppError> {
    let copy = copy_structure(connection, change.table.as_deref())?;
    let draft = &change.draft;
    let has_text = |text: &Option<String>| text.as_ref().is_some_and(|text| !text.is_empty());
    let mut columns = draft.columns.iter();
    if has_text(&draft.comment) || columns.any(|column| has_text(&column.comment)) {
        return Err(refused("SQLite cannot store comments"));
    }
    let old_name = change.table.as_deref();
    if let Some(table) = old_name {
        Relation::find(&copy, table)?;
    }
    let is_same_name = old_name.is_some_and(|name| name.eq_ignore_ascii_case(&draft.name));
    if !is_same_name && is_taken(&copy, &draft.name)? {
        return Err(AppError::with_message(ErrorCode::TableExists, &draft.name));
    }
    let mut problems = problems(&copy)?;
    let plan = Plan {
        copy: &copy,
        draft,
        path: quote(&draft.name),
        statements: Vec::new(),
        destructive: false,
    };
    let preview = match old_name {
        Some(table) => plan.alter(table)?,
        None => plan.create()?,
    };
    if let Some(table) = old_name {
        for statement in STATEMENT_KINDS {
            if let Some(problem) = problems.remove(&(table.to_owned(), statement)) {
                problems.insert((draft.name.clone(), statement), problem);
            }
        }
    }
    let new_problems = self::problems(&copy)?;
    let mut caused = new_problems
        .into_iter()
        .filter(|(place, _)| !problems.contains_key(place));
    match caused.next() {
        Some(((object, _), message)) => Err(refused(format!("{object}: {message}"))),
        None => Ok(preview),
    }
}

pub fn apply(
    connection: &Connection,
    approved: &ApprovedTableChange,
) -> Result<AppliedTableChange, AppError> {
    let change = &approved.change;
    let statements = preview(connection, change)?.statements;
    if statements != approved.expected_statements {
        return Err(ErrorCode::TableChanged.into());
    }
    let copies_rows = statements
        .iter()
        .any(|statement| statement.starts_with("DROP TABLE"));
    let table = change.table.as_deref().filter(|_| copies_rows);
    let before = match table {
        Some(table) => unmatched_rows(connection, table)?,
        None => BTreeMap::new(),
    };
    for statement in &statements {
        run_strictly(connection, statement)?;
    }
    if let Some(old_name) = table {
        let name = &change.draft.name;
        for (child, count) in unmatched_rows(connection, name)? {
            let old_child = if child == *name { old_name } else { &child };
            if count > before.get(old_child).copied().unwrap_or_default() {
                return Err(refused(format!(
                    "rows of table \"{child}\" would no longer match a foreign key"
                )));
            }
        }
    }
    Ok(AppliedTableChange { statements })
}

fn unmatched_rows(connection: &Connection, table: &str) -> Result<BTreeMap<String, i64>, AppError> {
    let mut unmatched = BTreeMap::new();
    for (name, definition) in definitions(connection)? {
        let mut keys = definition.foreign_keys();
        if name == table || keys.any(|(_, key)| key.table.eq_ignore_ascii_case(table)) {
            let count = connection.query_row(UNMATCHED_ROWS, [&name], |row| row.get(0));
            unmatched.insert(name, count.unwrap_or(i64::MAX));
        }
    }
    Ok(unmatched)
}

fn copy_structure(connection: &Connection, table: Option<&str>) -> Result<Connection, AppError> {
    let mut copy = Connection::open_in_memory().map_err(from_sqlite)?;
    connection::prepare(&mut copy).map_err(from_sqlite)?;
    let parts = list(connection, SCHEMA_PARTS, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    for (name, owner, sql) in parts {
        let copied = run(&copy, &sql);
        let is_needed = table.is_some_and(|table| table.eq_ignore_ascii_case(&owner));
        if is_needed && !is_taken(&copy, &name)? {
            copied?;
        }
    }
    Ok(copy)
}

// SQLite itself checks ALTER TABLE for this, and refuses old schemas when the option is off.
fn run_strictly(connection: &Connection, statement: &str) -> Result<(), AppError> {
    let allows_text_in_double_quotes = statement.starts_with("ALTER TABLE");
    connection
        .set_db_config(
            DbConfig::SQLITE_DBCONFIG_DQS_DDL,
            allows_text_in_double_quotes,
        )
        .map_err(from_sqlite)?;
    run(connection, statement)
}

fn is_taken(connection: &Connection, name: &str) -> Result<bool, AppError> {
    connection
        .query_row(NAME_IS_TAKEN, [name], |row| row.get(0))
        .map_err(from_sqlite)
}

fn run(connection: &Connection, statement: &str) -> Result<(), AppError> {
    let mut statement = connection.prepare(statement).map_err(from_sqlite)?;
    let mut rows = statement.raw_query();
    while rows.next().map_err(from_sqlite)?.is_some() {}
    Ok(())
}

const STATEMENT_KINDS: [&str; 4] = ["SELECT", "INSERT", "UPDATE", "DELETE"];

type Problems = BTreeMap<(String, &'static str), String>;

fn problems(connection: &Connection) -> Result<Problems, AppError> {
    let objects = list(connection, RUNNABLE_OBJECTS, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, bool>(1)?,
            row.get::<_, bool>(2)?,
        ))
    })?;
    let mut problems = Problems::new();
    for (name, is_view, has_triggers) in objects {
        let path = quote(&name);
        let mut statements = vec![("SELECT", format!("SELECT * FROM {path}"))];
        if !is_view || has_triggers {
            let changed = Relation::find(connection, &name).map(|relation| {
                let columns = relation.columns.iter().filter(|c| !c.column.generated);
                let assignments = columns.map(|c| format!("{0} = {0}", c.identifier));
                assignments.collect::<Vec<_>>().join(", ")
            });
            statements.push(("INSERT", format!("INSERT INTO {path} DEFAULT VALUES")));
            statements.push(("DELETE", format!("DELETE FROM {path}")));
            statements.extend(
                changed
                    .ok()
                    .map(|c| ("UPDATE", format!("UPDATE {path} SET {c}"))),
            );
        }
        for (kind, statement) in statements {
            if let Err(error) = connection.prepare(&statement).map_err(from_sqlite) {
                let message = error.message.unwrap_or_default();
                problems.insert((name.clone(), kind), message);
            }
        }
    }
    Ok(problems)
}

struct Plan<'a> {
    copy: &'a Connection,
    draft: &'a TableDraft,
    path: String,
    statements: Vec<String>,
    destructive: bool,
}

type Named = Vec<(String, Constraint)>;

#[derive(Default)]
struct IndexChanges<'a> {
    dropped: Vec<String>,
    renamed: Vec<(String, &'a str)>,
    added: Vec<(&'a IndexDraft, Option<String>)>,
}

impl<'a> Plan<'a> {
    fn finish(self) -> TableChangePreview {
        TableChangePreview {
            statements: self.statements,
            destructive: self.destructive,
        }
    }

    fn run(&mut self, statement: String) -> Result<(), AppError> {
        run_strictly(self.copy, &statement)?;
        self.statements.push(statement);
        Ok(())
    }

    fn create(mut self) -> Result<TableChangePreview, AppError> {
        let draft = self.draft;
        let mut columns = draft.columns.iter();
        if columns.any(|column| column.original_name.is_some()) {
            return Err(ErrorCode::RequestInvalid.into());
        }
        let mut definition = Definition {
            columns: Vec::new(),
            constraints: Vec::new(),
            options: String::new(),
        };
        for column in &draft.columns {
            definition.columns.push(new_column(column, false)?);
        }
        for index in draft.indexes.iter().filter(|index| index.primary) {
            let key = self.key_constraint(index, index.name.clone())?;
            definition.constraints.push(key);
        }
        self.require_values(&mut definition, None);
        self.check_identity()?;
        for key in &draft.foreign_keys {
            let key = self.foreign_key_constraint(key, key.name.clone(), "")?;
            definition.constraints.push(key);
        }
        self.run(definition.create(&draft.name))?;
        for index in draft.indexes.iter().filter(|index| !index.primary) {
            self.create_index(index, None)?;
        }
        Ok(self.finish())
    }

    fn alter(mut self, table: &str) -> Result<TableChangePreview, AppError> {
        let relation = Relation::find(self.copy, table)?;
        let definition = relation.definition.as_ref();
        if relation.kind == TableKind::View || definition.is_none() {
            let kind = if relation.is_virtual {
                "virtual table"
            } else {
                "view"
            };
            return Err(refused(format!(
                "{kind} \"{table}\" cannot be changed here"
            )));
        }
        let old = structure::read(self.copy, table)?;
        self.check_original_names(&old)?;
        let names: Vec<_> = definition
            .iter()
            .flat_map(|definition| definition.named_constraints(table))
            .map(|(name, _)| name)
            .collect();
        let dropped = self.rename(table, &old)?;

        let relation = Relation::find(self.copy, &self.draft.name)?;
        let definition = relation.definition.as_ref().ok_or(ErrorCode::Unexpected)?;
        let constraints = definition.named_constraints(table).into_iter();
        let named: Named = names
            .into_iter()
            .zip(constraints.map(|(_, constraint)| constraint.clone()))
            .collect();
        let mut wanted = definition.clone();
        let indexes = self.change_indexes(&relation, &old, &named, &mut wanted)?;
        self.change_foreign_keys(table, &old, &named, &mut wanted)?;
        self.change_columns(&old, &dropped, &mut wanted)?;
        self.check_identity()?;

        let kept = self.kept_index_statements(&indexes.renamed)?;
        let renamed = indexes.renamed.iter().map(|(old, _)| old);
        for name in indexes.dropped.iter().chain(renamed) {
            self.run(format!("DROP INDEX {};", quote(name)))?;
        }
        if wanted != *definition {
            self.change_table(&relation, definition, &wanted)?;
        }
        for statement in kept {
            self.run(statement)?;
        }
        for (index, old_name) in indexes.added {
            self.create_index(index, old_name)?;
        }
        Ok(self.finish())
    }

    fn check_original_names(&self, old: &Structure) -> Result<(), AppError> {
        let check = |kind: &str, wanted: Vec<&String>, known: Vec<&String>| {
            let mut seen = HashSet::new();
            for name in wanted {
                if !known.contains(&name) {
                    let message = format!("{kind} \"{name}\" does not exist");
                    return Err(AppError::with_message(ErrorCode::TableChanged, message));
                }
                if !seen.insert(name) {
                    return Err(ErrorCode::RequestInvalid.into());
                }
            }
            Ok(())
        };
        let draft = self.draft;
        let columns = draft.columns.iter();
        let indexes = draft.indexes.iter();
        let keys = draft.foreign_keys.iter();
        check(
            "column",
            columns.filter_map(|c| c.original_name.as_ref()).collect(),
            old.columns.iter().map(|c| &c.column.name).collect(),
        )?;
        check(
            "index",
            indexes.filter_map(|i| i.original_name.as_ref()).collect(),
            old.indexes.iter().map(|index| &index.name).collect(),
        )?;
        check(
            "constraint",
            keys.filter_map(|key| key.original_name.as_ref()).collect(),
            old.foreign_keys.iter().map(|key| &key.name).collect(),
        )
    }

    fn rename(&mut self, table: &str, old: &Structure) -> Result<Vec<String>, AppError> {
        let draft = self.draft;
        if table != draft.name {
            let mut from = table.to_owned();
            if table.eq_ignore_ascii_case(&draft.name) {
                let temporary = self.free_name(&format!("renaming_{table}"))?;
                self.run(rename_table(&from, &temporary))?;
                from = temporary;
            }
            self.run(rename_table(&from, &draft.name))?;
        }

        let mut wanted: Vec<(&str, &str)> = Vec::new();
        for column in &draft.columns {
            if let Some(old) = &column.original_name {
                wanted.push((old, &column.name));
            }
        }
        let dropped: Vec<_> = old
            .columns
            .iter()
            .map(|column| column.column.name.as_str())
            .filter(|name| wanted.iter().all(|(old, _)| old != name))
            .map(|name| {
                let is_free = |name: &str| {
                    wanted
                        .iter()
                        .all(|(_, new)| !new.eq_ignore_ascii_case(name))
                };
                if is_free(name) {
                    (name, name.to_owned())
                } else {
                    let usual = format!("dropped_{name}");
                    (name, free_name(&usual, |name| !is_free(name)))
                }
            })
            .collect();
        wanted.extend(dropped.iter().map(|(old, new)| (*old, new.as_str())));
        for (old, new) in renames(wanted) {
            let (path, old, new) = (&self.path, quote(&old), quote(&new));
            self.run(format!("ALTER TABLE {path} RENAME COLUMN {old} TO {new};"))?;
        }
        Ok(dropped.into_iter().map(|(_, name)| name).collect())
    }

    fn change_indexes(
        &self,
        relation: &Relation,
        old: &Structure,
        named: &Named,
        wanted: &mut Definition,
    ) -> Result<IndexChanges<'a>, AppError> {
        let draft = self.draft;
        let created = created_indexes(self.copy, relation)?;
        let mut changes = IndexChanges::default();
        for index in &old.indexes {
            let mut drafts = draft.indexes.iter();
            let kept = drafts.find(|draft| draft.original_name.as_ref() == Some(&index.name));
            let constraint = named.iter().find_map(|(name, constraint)| {
                let is_key = key_of(constraint).is_some();
                (is_key && *name == index.name).then_some(constraint)
            });
            if let Some(kept) = kept
                && self.is_same_index(index, kept, old)
            {
                let new_name = kept.name.as_deref().filter(|name| *name != index.name);
                match (new_name, constraint) {
                    (None, _) => {}
                    (Some(name), Some(constraint)) => rename_part(wanted, constraint, name),
                    (Some(name), None) => changes.renamed.push((index.name.clone(), name)),
                }
                continue;
            }
            match constraint {
                Some(constraint) => remove_part(wanted, constraint),
                None => changes.dropped.push(index.name.clone()),
            }
            let Some(kept) = kept else {
                continue;
            };
            let is_plain = match constraint {
                Some(constraint) => key_of(constraint).is_some_and(|key| key.is_plain),
                None => created
                    .iter()
                    .any(|created| created.index.name == index.name && created.is_plain),
            };
            if !is_plain {
                return Err(would_lose_options("index", &index.name));
            }
            if kept.primary || kept.unique && constraint.is_some() {
                let written = constraint.and_then(|constraint| constraint.name.clone());
                let name = match &kept.name {
                    Some(name) if *name != index.name => Some(name.clone()),
                    _ => written,
                };
                wanted.constraints.push(self.key_constraint(kept, name)?);
            } else {
                changes.added.push((kept, Some(index.name.clone())));
            }
        }
        for index in draft.indexes.iter().filter(|i| i.original_name.is_none()) {
            if index.primary {
                let key = self.key_constraint(index, index.name.clone())?;
                wanted.constraints.push(key);
            } else {
                changes.added.push((index, None));
            }
        }
        Ok(changes)
    }

    fn is_same_index(&self, old: &TableIndex, index: &IndexDraft, table: &Structure) -> bool {
        let had_identity = table.columns.iter().any(|column| column.identity.is_some());
        let has_identity = self.draft.columns.iter().any(|column| column.identity);
        old.primary == index.primary
            && old.unique == (index.unique || index.primary)
            && (!old.primary || had_identity == has_identity)
            && self.are_same_columns(&old.columns, &index.columns, table)
    }

    fn change_foreign_keys(
        &self,
        table: &str,
        old: &Structure,
        named: &Named,
        wanted: &mut Definition,
    ) -> Result<(), AppError> {
        for key in &old.foreign_keys {
            let constraint = named.iter().find_map(|(name, constraint)| {
                let part = foreign_key_of(constraint).filter(|_| *name == key.name);
                part.map(|part| (constraint, part))
            });
            let (constraint, part) = constraint.ok_or(ErrorCode::Unexpected)?;
            let mut drafts = self.draft.foreign_keys.iter();
            let kept = drafts.find(|draft| draft.original_name.as_ref() == Some(&key.name));
            let new_name = kept
                .and_then(|kept| kept.name.as_deref())
                .filter(|name| *name != key.name);
            if let Some(kept) = kept
                && self.is_same_foreign_key(table, key, kept, old)
            {
                if let Some(name) = new_name {
                    rename_part(wanted, constraint, name);
                }
                continue;
            }
            remove_part(wanted, constraint);
            if let Some(kept) = kept {
                let name = new_name.map(str::to_owned).or(constraint.name.clone());
                let changed = self.foreign_key_constraint(kept, name, &part.rest)?;
                wanted.constraints.push(changed);
            }
        }
        for key in &self.draft.foreign_keys {
            if key.original_name.is_none() {
                let added = self.foreign_key_constraint(key, key.name.clone(), "")?;
                wanted.constraints.push(added);
            }
        }
        Ok(())
    }

    fn is_same_foreign_key(
        &self,
        table: &str,
        old: &ForeignKey,
        key: &ForeignKeyDraft,
        structure: &Structure,
    ) -> bool {
        let has_same_target = if old.referenced_table == table {
            let columns = &old.referenced_columns;
            (key.referenced_table == table || key.referenced_table == self.draft.name)
                && self.are_same_columns(columns, &key.referenced_columns, structure)
        } else {
            old.referenced_table == key.referenced_table
                && old.referenced_columns == key.referenced_columns
        };
        has_same_target
            && key.referenced_schema == SCHEMA
            && old.on_update == key.on_update
            && old.on_delete == key.on_delete
            && self.are_same_columns(&old.columns, &key.columns, structure)
    }

    fn change_columns(
        &mut self,
        old: &Structure,
        dropped: &[String],
        wanted: &mut Definition,
    ) -> Result<(), AppError> {
        wanted
            .columns
            .retain(|column| !dropped.contains(&column.name));
        self.destructive |= !dropped.is_empty();
        let is_strict = has_option(wanted, "STRICT");
        for column in &self.draft.columns {
            let Some(old) = find_column(old, column) else {
                wanted.columns.push(new_column(column, is_strict)?);
                continue;
            };
            let written = wanted.columns.iter_mut().find(|c| c.name == column.name);
            let written = written.ok_or(ErrorCode::Unexpected)?;
            if old.column.type_name != column.type_name {
                check_type(&column.type_name)?;
                written.type_name = column.type_name.trim().to_owned();
                let old_affinity = Affinity::of(&old.column.type_name, is_strict);
                let affinity = Affinity::of(&written.type_name, is_strict);
                self.destructive |= !affinity.keeps_values_of(old_affinity);
            }
            let is_generated = old.column.generated;
            if !is_generated && !is_same_default(old, column, is_strict) {
                let is_default = |part: &Constraint| part.kind == ConstraintKind::Default;
                written.constraints.retain(|part| !is_default(part));
                written
                    .constraints
                    .extend(default_constraint(column, is_strict));
            }
        }
        self.require_values(wanted, Some(old));
        Ok(())
    }

    fn require_values(&self, wanted: &mut Definition, old: Option<&Structure>) {
        let key = wanted.primary_key().cloned();
        let implies_values = has_option(wanted, "STRICT") || has_option(wanted, "WITHOUT ROWID");
        for column in &self.draft.columns {
            let old = old.and_then(|old| find_column(old, column));
            let Some(written) = wanted.columns.iter_mut().find(|c| c.name == column.name) else {
                continue;
            };
            let is_key = key
                .as_ref()
                .is_some_and(|key| key.columns.contains(&column.name));
            let is_rowid = key.as_ref().is_some_and(|key| {
                key.columns == [column.name.as_str()]
                    && written.type_name.eq_ignore_ascii_case("INTEGER")
            });
            let joins_key = is_key && old.is_none_or(|old| !old.column.primary_key);
            let is_not_null = |part: &Constraint| part.kind == ConstraintKind::NotNull;
            let has_values = is_rowid || is_key && implies_values;
            if !column.nullable || joins_key {
                if !has_values && !written.constraints.iter().any(is_not_null) {
                    written.constraints.insert(
                        0,
                        Constraint {
                            name: None,
                            kind: ConstraintKind::NotNull,
                            text: "NOT NULL".to_owned(),
                        },
                    );
                }
            } else if old.is_some_and(|old| !old.column.nullable) {
                written.constraints.retain(|part| !is_not_null(part));
            }
        }
    }

    fn change_table(
        &mut self,
        relation: &Relation,
        definition: &Definition,
        wanted: &Definition,
    ) -> Result<(), AppError> {
        let is_added = |column: &&ColumnDraft| column.original_name.is_none();
        let can_add = self.draft.columns.iter().filter(is_added).all(|column| {
            let has_value = matches!(column.default, DefaultDraft::Value { .. });
            has_value || column.default == DefaultDraft::None && column.nullable
        });
        if can_add
            && wanted.columns.starts_with(&definition.columns)
            && wanted.constraints == definition.constraints
        {
            for column in &wanted.columns[definition.columns.len()..] {
                let path = &self.path;
                self.run(format!("ALTER TABLE {path} ADD COLUMN {};", column.write()))?;
            }
            return Ok(());
        }
        self.rebuild(relation, definition, wanted)
    }

    fn rebuild(
        &mut self,
        relation: &Relation,
        definition: &Definition,
        wanted: &Definition,
    ) -> Result<(), AppError> {
        let name = &self.draft.name;
        let path = self.path.clone();
        let new_name = self.free_name(&format!("new_{name}"))?;
        let new_path = quote(&new_name);
        let kept = self.draft.columns.iter().filter(|column| {
            let mut columns = relation.columns.iter();
            column.original_name.is_some()
                && columns.any(|c| c.column.name == column.name && !c.column.generated)
        });
        let mut columns: Vec<_> = kept.map(|column| quote(&column.name)).collect();
        let will_have_rowid_key = wanted.primary_key().is_some_and(|key| {
            let mut columns = wanted.columns.iter();
            key.columns.len() == 1
                && columns.any(|column| {
                    column.name == key.columns[0]
                        && column.type_name.eq_ignore_ascii_case("INTEGER")
                })
        });
        if let Some(rowid) = relation.rowid
            && !relation.has_alias_of_rowid()
            && !will_have_rowid_key
            && wanted
                .columns
                .iter()
                .all(|c| !c.name.eq_ignore_ascii_case(rowid))
        {
            columns.insert(0, rowid.to_owned());
        }
        let columns = columns.join(", ");
        let is_counted =
            |table: &Definition| table.primary_key().is_some_and(|key| key.autoincrement);
        let attached = self.attached_parts(name)?;

        self.run(wanted.create(&new_name))?;
        self.run(format!(
            "INSERT INTO {new_path} ({columns}) SELECT {columns} FROM {path};"
        ))?;
        if is_counted(definition) && is_counted(wanted) {
            let (old, new) = (quote_text(name), quote_text(&new_name));
            self.run(format!("DELETE FROM sqlite_sequence WHERE name = {new};"))?;
            self.run(format!(
                "INSERT INTO sqlite_sequence (name, seq) \
                SELECT {new}, seq FROM sqlite_sequence WHERE name = {old};"
            ))?;
        }
        self.run(format!("DROP TABLE {path};"))?;
        self.run("PRAGMA legacy_alter_table = ON;".to_owned())?;
        self.run(rename_table(&new_name, name))?;
        self.run("PRAGMA legacy_alter_table = OFF;".to_owned())?;
        for sql in attached {
            self.run(format!("{sql};"))?;
        }
        Ok(())
    }

    fn attached_parts(&self, table: &str) -> Result<Vec<String>, AppError> {
        let mut statement = self.copy.prepare(ATTACHED_PARTS).map_err(from_sqlite)?;
        statement
            .query_map([table], |row| row.get(0))
            .and_then(Iterator::collect)
            .map_err(from_sqlite)
    }

    fn kept_index_statements(&self, renamed: &[(String, &str)]) -> Result<Vec<String>, AppError> {
        let statements = renamed.iter().map(|(old, new)| {
            let sql: Option<String> = self
                .copy
                .query_row(
                    "SELECT sql FROM sqlite_schema WHERE type = 'index' AND name = ?1",
                    [old],
                    |row| row.get(0),
                )
                .optional()
                .map_err(from_sqlite)?;
            let sql = sql.and_then(|sql| rename_index(&sql, new));
            let sql = sql.ok_or(ErrorCode::Unexpected)?;
            Ok(format!("{sql};"))
        });
        statements.collect()
    }

    fn create_index(&mut self, index: &IndexDraft, old: Option<String>) -> Result<(), AppError> {
        let columns = self.columns(&index.columns)?;
        let name = match index.name.clone().or(old) {
            Some(name) => name,
            None => self.free_name(&format!("{}_{}_idx", self.draft.name, columns.join("_")))?,
        };
        let unique = if index.unique { "UNIQUE " } else { "" };
        self.run(format!(
            "CREATE {unique}INDEX {} ON {} ({});",
            quote(&name),
            self.path,
            quote_all(&columns)
        ))
    }

    fn free_name(&self, usual: &str) -> Result<String, AppError> {
        let taken = list(self.copy, "SELECT lower(name) FROM sqlite_schema", |row| {
            row.get::<_, String>(0)
        })?;
        Ok(free_name(usual, |name| {
            taken.contains(&name.to_ascii_lowercase())
        }))
    }

    fn check_identity(&self) -> Result<(), AppError> {
        let mut identities = self.draft.columns.iter().filter(|column| column.identity);
        let Some(column) = identities.next() else {
            return Ok(());
        };
        let mut indexes = self.draft.indexes.iter().filter(|index| index.primary);
        let is_only_key = indexes.next().is_some_and(|index| {
            index.columns.len() == 1 && self.find_draft(&index.columns[0]) == Some(column)
        });
        if !is_only_key || identities.next().is_some() {
            return Err(refused(format!(
                "column \"{}\" must be the only column of the primary key to be an identity",
                column.name
            )));
        }
        Ok(())
    }

    fn key_constraint(
        &self,
        index: &IndexDraft,
        name: Option<String>,
    ) -> Result<Constraint, AppError> {
        let columns = self.columns(&index.columns)?;
        let autoincrement = index.primary && self.draft.columns.iter().any(|c| c.identity);
        let list = quote_all(&columns);
        let key = KeyDefinition {
            columns,
            autoincrement,
            is_plain: true,
        };
        let option = if autoincrement { " AUTOINCREMENT" } else { "" };
        Ok(if index.primary {
            Constraint {
                name,
                kind: ConstraintKind::PrimaryKey(key),
                text: format!("PRIMARY KEY ({list}{option})"),
            }
        } else {
            Constraint {
                name,
                kind: ConstraintKind::Unique(key),
                text: format!("UNIQUE ({list})"),
            }
        })
    }

    fn foreign_key_constraint(
        &self,
        key: &ForeignKeyDraft,
        name: Option<String>,
        rest: &str,
    ) -> Result<Constraint, AppError> {
        let actions = [&key.on_update, &key.on_delete];
        let is_known = |action: &&String| REFERENCE_ACTIONS.contains(&action.as_str());
        if key.referenced_schema != SCHEMA || !actions.iter().all(is_known) {
            return Err(ErrorCode::RequestInvalid.into());
        }
        let columns = self.columns(&key.columns)?;
        let is_own = key.referenced_table == self.draft.name;
        let referenced_columns = if is_own {
            self.columns(&key.referenced_columns)?
        } else {
            key.referenced_columns.clone()
        };
        let mut text = format!(
            "FOREIGN KEY ({}) REFERENCES {} ({})",
            quote_all(&columns),
            quote(&key.referenced_table),
            quote_all(&referenced_columns)
        );
        for (event, action) in [("UPDATE", &key.on_update), ("DELETE", &key.on_delete)] {
            if action != REFERENCE_ACTIONS[0] {
                text.push_str(&format!(" ON {event} {action}"));
            }
        }
        text.push_str(rest);
        Ok(Constraint {
            name,
            text,
            kind: ConstraintKind::ForeignKey(ForeignKeyDefinition {
                columns,
                table: key.referenced_table.clone(),
                referenced_columns,
                on_update: key.on_update.clone(),
                on_delete: key.on_delete.clone(),
                rest: rest.to_owned(),
            }),
        })
    }

    fn are_same_columns(&self, old: &[String], wanted: &[String], table: &Structure) -> bool {
        let is_same = |old: &String, wanted: &String| {
            let mut columns = table.columns.iter();
            if columns.any(|column| column.column.name.eq_ignore_ascii_case(old)) {
                let column = self.find_draft(wanted);
                let original = column.and_then(|column| column.original_name.as_ref());
                original.is_some_and(|name| name.eq_ignore_ascii_case(old))
            } else {
                old == wanted
            }
        };
        old.len() == wanted.len() && old.iter().zip(wanted).all(|(old, new)| is_same(old, new))
    }

    fn find_draft(&self, name: &str) -> Option<&'a ColumnDraft> {
        let columns = &self.draft.columns;
        let named = columns.iter().find(|column| column.name == name);
        named.or_else(|| {
            let mut columns = columns.iter();
            columns.find(|column| column.original_name.as_deref() == Some(name))
        })
    }

    fn columns(&self, names: &[String]) -> Result<Vec<String>, AppError> {
        let columns = names.iter().map(|name| {
            self.find_draft(name)
                .map(|column| column.name.clone())
                .ok_or_else(|| refused(format!("column \"{name}\" does not exist")))
        });
        columns.collect()
    }
}

fn find_column<'a>(table: &'a Structure, draft: &ColumnDraft) -> Option<&'a StructureColumn> {
    let name = draft.original_name.as_ref()?;
    table
        .columns
        .iter()
        .find(|column| column.column.name == *name)
}

fn key_of(constraint: &Constraint) -> Option<&KeyDefinition> {
    match &constraint.kind {
        ConstraintKind::PrimaryKey(key) | ConstraintKind::Unique(key) => Some(key),
        _ => None,
    }
}

fn foreign_key_of(constraint: &Constraint) -> Option<&ForeignKeyDefinition> {
    match &constraint.kind {
        ConstraintKind::ForeignKey(key) => Some(key),
        _ => None,
    }
}

fn part_lists(definition: &mut Definition) -> impl Iterator<Item = &mut Vec<Constraint>> {
    let of_columns = definition.columns.iter_mut().map(|c| &mut c.constraints);
    of_columns.chain([&mut definition.constraints])
}

fn remove_part(definition: &mut Definition, constraint: &Constraint) {
    for parts in part_lists(definition) {
        if let Some(index) = parts.iter().position(|part| part == constraint) {
            parts.remove(index);
            return;
        }
    }
}

fn rename_part(definition: &mut Definition, constraint: &Constraint, name: &str) {
    let mut parts = part_lists(definition).flatten();
    if let Some(part) = parts.find(|part| *part == constraint) {
        part.name = Some(name.to_owned());
    }
}

fn has_option(definition: &Definition, option: &str) -> bool {
    let words: Vec<_> = definition.options.split_whitespace().collect();
    words.join(" ").to_ascii_uppercase().contains(option)
}

fn check_type(name: &str) -> Result<(), AppError> {
    if is_type_name(name) {
        Ok(())
    } else {
        Err(refused(format!("type \"{name}\" is not valid")))
    }
}

fn new_column(column: &ColumnDraft, is_strict: bool) -> Result<ColumnDefinition, AppError> {
    check_type(&column.type_name)?;
    Ok(ColumnDefinition {
        name: column.name.clone(),
        type_name: column.type_name.trim().to_owned(),
        constraints: default_constraint(column, is_strict).into_iter().collect(),
    })
}

fn default_constraint(column: &ColumnDraft, is_strict: bool) -> Option<Constraint> {
    let sql = match &column.default {
        DefaultDraft::None => return None,
        DefaultDraft::Value { text } => value_sql(text, &column.type_name, is_strict),
        DefaultDraft::Expression { sql } => format!("({})", sql.trim()),
    };
    Some(Constraint {
        name: None,
        kind: ConstraintKind::Default,
        text: format!("DEFAULT {sql}"),
    })
}

fn value_sql(text: &str, type_name: &str, is_strict: bool) -> String {
    let affinity = Affinity::of(type_name, is_strict);
    let value = match column_kind(type_name, affinity) {
        ColumnKind::Boolean => read_boolean(text),
        ColumnKind::Binary => read_blob(text),
        _ => None,
    };
    let number = read_written_number(text).filter(|_| affinity != Affinity::Text);
    let value = value.or(number);
    value.map_or_else(|| quote_text(text), |value| literal((&value).into()))
}

fn is_same_default(old: &StructureColumn, column: &ColumnDraft, is_strict: bool) -> bool {
    match (old.default.as_deref(), &column.default) {
        (None, DefaultDraft::None) => true,
        (Some(old), DefaultDraft::Expression { sql }) => old == sql.trim(),
        (Some(sql), DefaultDraft::Value { text }) => {
            let is_bare = matches!(old.column.kind, ColumnKind::Number | ColumnKind::Boolean);
            sql == value_sql(text, &old.column.type_name, is_strict)
                || sql == quote_text(text)
                || is_bare && sql == text
        }
        _ => false,
    }
}

fn rename_table(from: &str, to: &str) -> String {
    format!("ALTER TABLE {} RENAME TO {};", quote(from), quote(to))
}

fn quote_all(names: &[String]) -> String {
    let names: Vec<_> = names.iter().map(|name| quote(name)).collect();
    names.join(", ")
}

fn would_lose_options(kind: &str, name: &str) -> AppError {
    refused(format!(
        "{kind} \"{name}\" has options that would be lost; drop it and create a new one"
    ))
}
