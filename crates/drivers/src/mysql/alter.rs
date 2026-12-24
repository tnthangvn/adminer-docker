use std::collections::{BTreeMap, HashSet};

use ig_core::{
    AppError, AppliedTableChange, ApprovedTableChange, ColumnDraft, ColumnTypeGroup, ColumnTypes,
    DefaultDraft, ErrorCode, ForeignKey, ForeignKeyDraft, IndexDraft, StructureColumn, TableChange,
    TableChangePreview, TableDraft, TableKind, TablePath,
};
use mysql_async::Value;

use super::{
    SCHEMA,
    create::{Clause, Column, Index, list, tokens, with_renamed},
    errors::refused,
    pool::Connection,
    structure::{self, Loaded, shown_default},
    value::{literal, quote, unquote},
};
use crate::common::REFERENCE_ACTIONS;

const TYPES: &[(&str, &[&str])] = &[
    (
        "number",
        &[
            "tinyint",
            "smallint",
            "mediumint",
            "int",
            "bigint",
            "int unsigned",
            "bigint unsigned",
            "decimal(10,2)",
            "float",
            "double",
            "year",
        ],
    ),
    (
        "text",
        &[
            "varchar(255)",
            "char(36)",
            "tinytext",
            "text",
            "mediumtext",
            "longtext",
            "enum('a','b')",
            "set('a','b')",
        ],
    ),
    ("boolean", &["tinyint(1)"]),
    ("dateTime", &["date", "datetime", "timestamp", "time"]),
    ("json", &["json"]),
    (
        "binary",
        &[
            "binary(16)",
            "varbinary(255)",
            "tinyblob",
            "blob",
            "mediumblob",
            "longblob",
            "bit(1)",
        ],
    ),
    (
        "geometry",
        &[
            "geometry",
            "point",
            "linestring",
            "polygon",
            "multipoint",
            "multilinestring",
            "multipolygon",
            "geometrycollection",
        ],
    ),
];

const DEFAULT_FUNCTIONS: [&str; 4] = [
    "CURRENT_TIMESTAMP",
    "(CURRENT_DATE)",
    "(CURRENT_TIME)",
    "(UUID())",
];

const NAME_IS_TAKEN: &str = "\
SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ?";

const INTEGERS: [&str; 5] = ["tinyint", "smallint", "mediumint", "int", "bigint"];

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

pub async fn preview(
    client: &mut Connection,
    database: &str,
    change: &TableChange,
) -> Result<TableChangePreview, AppError> {
    let draft = &change.draft;
    let current = match &change.table {
        Some(table) => {
            let path = TablePath {
                database,
                schema: SCHEMA,
                table,
            };
            let current = structure::load(client, path).await?;
            if current.structure.kind == TableKind::View {
                return Err(refused(format!("'{table}' is a view")));
            }
            Some(current)
        }
        None => None,
    };
    if change.table.as_ref() != Some(&draft.name) {
        let path = vec![Value::from(database), Value::from(draft.name.as_str())];
        if !client.query::<1>(NAME_IS_TAKEN, path).await?.is_empty() {
            return Err(AppError::with_message(ErrorCode::TableExists, &draft.name));
        }
    }
    for column in &draft.columns {
        check_type(&column.type_name)?;
    }
    let plan = Plan {
        database,
        old_name: change.table.as_deref(),
        draft,
        is_mariadb: client.is_mariadb,
    };
    match &current {
        Some(current) => plan.alter(current),
        None => plan.create(),
    }
}

pub async fn apply(
    client: &mut Connection,
    database: &str,
    approved: &ApprovedTableChange,
) -> Result<AppliedTableChange, AppError> {
    let statements = preview(client, database, &approved.change)
        .await?
        .statements;
    if statements != approved.expected_statements {
        return Err(ErrorCode::TableChanged.into());
    }
    for (applied, statement) in statements.iter().enumerate() {
        client.run(statement).await.map_err(|mut error| {
            if let Some(message) = error.message.as_mut().filter(|_| applied > 0) {
                let total = statements.len();
                message.push_str(&format!(
                    "\n{applied} of {total} statements had already run and cannot be undone"
                ));
            }
            error
        })?;
    }
    Ok(AppliedTableChange { statements })
}

fn check_type(type_name: &str) -> Result<(), AppError> {
    let words = tokens(type_name);
    let is_word = |word: &str| word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let is_argument = |item: &str| {
        let is_text = item.starts_with('\'') && tokens(item).len() == 1;
        is_text || !item.is_empty() && item.bytes().all(|c| c.is_ascii_digit())
    };
    let is_valid = words.first().is_some_and(|word| is_word(word))
        && words.iter().all(|word| {
            if word.starts_with('(') {
                word.ends_with(')') && list(word).into_iter().all(is_argument)
            } else {
                is_word(word)
                    && !matches!(
                        word.to_ascii_uppercase().as_str(),
                        "NOT" | "NULL" | "DEFAULT"
                    )
            }
        });
    if is_valid {
        Ok(())
    } else {
        Err(refused(format!("Invalid column type: '{type_name}'")))
    }
}

struct Plan<'a> {
    database: &'a str,
    old_name: Option<&'a str>,
    draft: &'a TableDraft,
    is_mariadb: bool,
}

impl Plan<'_> {
    fn create(&self) -> Result<TableChangePreview, AppError> {
        let draft = self.draft;
        if draft.columns.iter().any(|c| c.original_name.is_some()) {
            return Err(ErrorCode::RequestInvalid.into());
        }
        let columns = draft.columns.iter();
        let mut lines: Vec<_> = columns.map(|c| self.new_column(c).definition()).collect();
        for index in &draft.indexes {
            lines.push(self.index_definition(index, None)?);
        }
        for key in &draft.foreign_keys {
            lines.push(self.key_definition(key, None)?);
        }
        let comment = match wanted(&draft.comment) {
            Some(text) => format!(" COMMENT={}", literal(text)),
            None => String::new(),
        };
        Ok(TableChangePreview {
            statements: vec![format!(
                "CREATE TABLE {} (\n  {}\n){comment};",
                quote(&draft.name),
                lines.join(",\n  ")
            )],
            destructive: false,
        })
    }

    fn alter(&self, current: &Loaded) -> Result<TableChangePreview, AppError> {
        self.check_original_names(current)?;
        let draft = self.draft;
        let old_keys = &current.structure.foreign_keys;
        let changed_keys: Vec<_> = old_keys
            .iter()
            .filter(|old| {
                let mut keys = draft.foreign_keys.iter();
                let wanted = keys.find(|key| key.original_name.as_ref() == Some(&old.name));
                wanted.is_none_or(|key| !self.is_same_key(old, key))
            })
            .collect();
        let old_indexes = &current.parts.indexes;
        let changed_indexes: Vec<_> = old_indexes
            .iter()
            .filter(|old| {
                let mut indexes = draft.indexes.iter();
                let wanted = indexes.find(|index| index.original_name.as_ref() == Some(&old.name));
                wanted.is_none_or(|index| !self.is_same_index(old, index))
            })
            .collect();

        let mut destructive = false;
        let mut actions = Vec::new();
        for index in &changed_indexes {
            actions.push(if index.is_primary() {
                "DROP PRIMARY KEY".to_owned()
            } else {
                format!("DROP INDEX {}", quote(&index.name))
            });
        }
        for column in &current.parts.columns {
            if self.kept_column(&column.name).is_none() {
                actions.push(format!("DROP COLUMN {}", quote(&column.name)));
                destructive = true;
            }
        }
        for (index, column) in draft.columns.iter().enumerate() {
            let Some((old, part)) = find_column(current, column) else {
                let definition = self.new_column(column).definition();
                let is_last = draft.columns[index..]
                    .iter()
                    .all(|column| column.original_name.is_none());
                let place = match index.checked_sub(1).map(|index| &draft.columns[index]) {
                    _ if is_last => String::new(),
                    Some(previous) => format!(" AFTER {}", quote(&previous.name)),
                    None => " FIRST".to_owned(),
                };
                actions.push(format!("ADD COLUMN {definition}{place}"));
                continue;
            };
            let wanted = self.changed_column(column, old, part);
            if wanted == *part {
                continue;
            }
            actions.push(if wanted.name == part.name {
                format!("MODIFY COLUMN {}", wanted.definition())
            } else {
                format!(
                    "CHANGE COLUMN {} {}",
                    quote(&part.name),
                    wanted.definition()
                )
            });
            destructive |= !keeps_values(&part.type_name, &wanted.type_name);
        }
        for index in &draft.indexes {
            let old = index.original_name.as_ref();
            let old = old.and_then(|name| old_indexes.iter().find(|old| old.name == *name));
            match (old, &index.name) {
                (Some(old), name) if !changed_indexes.contains(&old) => {
                    if let Some(name) = name.as_ref().filter(|name| **name != old.name)
                        && !old.is_primary()
                    {
                        let (old, new) = (quote(&old.name), quote(name));
                        actions.push(format!("RENAME INDEX {old} TO {new}"));
                    }
                }
                (old, _) => actions.push(format!("ADD {}", self.index_definition(index, old)?)),
            }
        }
        if wanted(&draft.comment) != wanted(&current.structure.comment) {
            let text = wanted(&draft.comment).unwrap_or_default();
            actions.push(format!("COMMENT = {}", literal(text)));
        }
        if self.old_name != Some(&draft.name) {
            actions.push(format!("RENAME TO {}", quote(&draft.name)));
        }

        let dropped_keys = changed_keys
            .iter()
            .map(|key| format!("DROP FOREIGN KEY {}", quote(&key.name)));
        let mut added_keys = Vec::new();
        for key in &draft.foreign_keys {
            let old = key.original_name.as_ref();
            let old = old.and_then(|name| old_keys.iter().find(|old| old.name == *name));
            if old.is_none_or(|old| changed_keys.contains(&old)) {
                added_keys.push(format!("ADD {}", self.key_definition(key, old)?));
            }
        }
        let old_name = self.old_name.unwrap_or(&draft.name);
        let steps = [
            (old_name, dropped_keys.collect()),
            (old_name, actions),
            (&*draft.name, added_keys),
        ];
        let statements = steps
            .into_iter()
            .filter(|(_, actions)| !actions.is_empty())
            .map(|(table, actions): (&str, Vec<String>)| {
                let separator = if actions.len() > 1 { "\n  " } else { " " };
                let actions = actions.join(",\n  ");
                format!("ALTER TABLE {}{separator}{actions};", quote(table))
            });
        Ok(TableChangePreview {
            statements: statements.collect(),
            destructive,
        })
    }

    fn check_original_names(&self, current: &Loaded) -> Result<(), AppError> {
        let (draft, old) = (self.draft, &current.structure);
        let columns = draft.columns.iter().map(|c| &c.original_name);
        let indexes = draft.indexes.iter().map(|index| &index.original_name);
        let keys = draft.foreign_keys.iter().map(|key| &key.original_name);
        check_names(
            "column",
            columns.flatten().collect(),
            old.columns.iter().map(|c| &c.column.name).collect(),
        )?;
        check_names(
            "index",
            indexes.flatten().collect(),
            old.indexes.iter().map(|index| &index.name).collect(),
        )?;
        check_names(
            "foreign key",
            keys.flatten().collect(),
            old.foreign_keys.iter().map(|key| &key.name).collect(),
        )
    }

    fn new_column(&self, column: &ColumnDraft) -> Column {
        let mut clauses = BTreeMap::new();
        let nullable = self.is_nullable(column);
        let nullability = if nullable { "NULL" } else { "NOT NULL" };
        clauses.insert(Clause::Nullability, nullability.to_owned());
        if column.identity {
            clauses.insert(Clause::AutoIncrement, "AUTO_INCREMENT".to_owned());
        } else if let Some(default) = self.default_clause(column) {
            clauses.insert(Clause::Default, default);
        }
        if let Some(text) = wanted(&column.comment) {
            clauses.insert(Clause::Comment, format!("COMMENT {}", literal(text)));
        }
        Column {
            name: column.name.clone(),
            type_name: column.type_name.trim().to_owned(),
            clauses,
        }
    }

    fn changed_column(&self, draft: &ColumnDraft, old: &StructureColumn, part: &Column) -> Column {
        let fresh = self.new_column(draft);
        let mut column = part.clone();
        column.name.clone_from(&fresh.name);
        if let Some(check) = column.clauses.get_mut(&Clause::Check) {
            *check = with_renamed(check, &part.name, &fresh.name);
        }
        let mut replace = |clause: Clause| match fresh.clauses.get(&clause) {
            Some(text) => column.clauses.insert(clause, text.clone()),
            None => column.clauses.remove(&clause),
        };
        let is_generated = old.column.generated;
        if self.is_nullable(draft) != old.column.nullable {
            replace(Clause::Nullability);
            if !old.column.nullable || part.default().is_none() {
                replace(Clause::Default);
            }
        }
        if draft.identity != old.identity.is_some() {
            replace(Clause::AutoIncrement);
            replace(Clause::Default);
        }
        if !is_generated && !draft.identity && !is_same_default(old, &draft.default) {
            replace(Clause::Default);
        }
        if wanted(&draft.comment) != wanted(&old.column.comment) {
            replace(Clause::Comment);
        }
        if !is_same_type(&old.column.type_name, &fresh.type_name) {
            column.type_name = fresh.type_name;
            let words = tokens(&column.type_name);
            let base = words[0].to_ascii_lowercase();
            let names_collation = words
                .iter()
                .any(|word| matches!(word.to_ascii_uppercase().as_str(), "CHARACTER" | "COLLATE"));
            let is_text = base.ends_with("char")
                || base.ends_with("text")
                || matches!(base.as_str(), "enum" | "set");
            if names_collation || !is_text {
                column.clauses.remove(&Clause::Charset);
                column.clauses.remove(&Clause::Collation);
            }
            if !matches!(base.as_str(), "datetime" | "timestamp") {
                column.clauses.remove(&Clause::OnUpdate);
            }
            let check = column.clauses.get(&Clause::Check);
            if check.is_some_and(|check| check.starts_with("CHECK (json_valid(")) {
                column.clauses.remove(&Clause::Check);
            }
        }
        column
    }

    fn is_nullable(&self, column: &ColumnDraft) -> bool {
        let mut primary = self.draft.indexes.iter().filter(|index| index.primary);
        let is_primary = primary.any(|index| {
            let mut names = index.columns.iter();
            names.any(|name| self.find_draft(name) == Some(column))
        });
        column.nullable && !column.identity && !is_primary
    }

    fn default_clause(&self, column: &ColumnDraft) -> Option<String> {
        let base = column.type_name.trim().to_ascii_lowercase();
        let base = base.split(['(', ' ']).next().unwrap_or_default();
        let sql = match &column.default {
            DefaultDraft::None => return None,
            DefaultDraft::Value { text } => match (base, text.as_str()) {
                ("bit", text) if text.bytes().all(|c| matches!(c, b'0' | b'1')) => {
                    format!("b'{text}'")
                }
                ("tinyint", "true") => "1".to_owned(),
                ("tinyint", "false") => "0".to_owned(),
                (_, text) => literal(text),
            },
            DefaultDraft::Expression { sql } => sql.trim().to_owned(),
        };
        let needs_expression = !self.is_mariadb
            && (base.ends_with("text") || base.ends_with("blob") || base == "json");
        let sql = if is_plain_default(&sql) && !(needs_expression && sql.starts_with('\'')) {
            sql
        } else {
            format!("({sql})")
        };
        Some(format!("DEFAULT {sql}"))
    }

    fn index_definition(
        &self,
        index: &IndexDraft,
        old: Option<&Index>,
    ) -> Result<String, AppError> {
        let kind = match old.map(|old| old.kind.as_str()) {
            _ if index.primary => "PRIMARY ",
            _ if index.unique => "UNIQUE ",
            Some("FULLTEXT") => "FULLTEXT ",
            Some("SPATIAL") => "SPATIAL ",
            Some("VECTOR") => "VECTOR ",
            _ => "",
        };
        let name = index.name.as_ref().or(old.map(|old| &old.name));
        let name = name.filter(|_| !index.primary);
        let name = name.map_or(String::new(), |name| format!("{} ", quote(name)));
        let mut parts = Vec::new();
        for column in &index.columns {
            let mut old_parts = old.into_iter().flat_map(|old| &old.parts);
            let old_part = old_parts.find(|part| self.is_same_part(part, column));
            let options = old_part.map_or("", |part| part.options.as_str());
            parts.push(match old_part {
                Some(part) if !part.is_column => format!("{column}{options}"),
                _ => format!("{}{options}", self.column(column)?),
            });
        }
        let rest = match old.map(|old| old.rest.as_str()) {
            None | Some("") => String::new(),
            Some(rest) => format!(" {rest}"),
        };
        Ok(format!("{kind}KEY {name}({}){rest}", parts.join(", ")))
    }

    fn key_definition(
        &self,
        key: &ForeignKeyDraft,
        old: Option<&ForeignKey>,
    ) -> Result<String, AppError> {
        let is_own = self.is_own_table(&key.referenced_schema, &key.referenced_table);
        let table = if is_own {
            quote(&self.draft.name)
        } else if self.is_own_database(&key.referenced_schema) {
            quote(&key.referenced_table)
        } else {
            let database = quote(&key.referenced_schema);
            format!("{database}.{}", quote(&key.referenced_table))
        };
        let names = |names: &[String], is_own: bool| {
            let names = names.iter().map(|name| match is_own {
                true => self.column(name),
                false => Ok(quote(name)),
            });
            Ok::<_, AppError>(names.collect::<Result<Vec<_>, _>>()?.join(", "))
        };
        let name = key.name.as_ref().or(old.map(|old| &old.name));
        let mut definition = format!(
            "{}FOREIGN KEY ({}) REFERENCES {table} ({})",
            name.map_or(String::new(), |name| format!("CONSTRAINT {} ", quote(name))),
            names(&key.columns, true)?,
            names(&key.referenced_columns, is_own)?
        );
        for (event, action) in [("DELETE", &key.on_delete), ("UPDATE", &key.on_update)] {
            if !REFERENCE_ACTIONS.contains(&action.as_str()) {
                return Err(ErrorCode::RequestInvalid.into());
            }
            if action != REFERENCE_ACTIONS[0] {
                definition.push_str(&format!(" ON {event} {action}"));
            }
        }
        Ok(definition)
    }

    fn is_same_key(&self, old: &ForeignKey, key: &ForeignKeyDraft) -> bool {
        let was_own =
            old.referenced_schema == SCHEMA && Some(old.referenced_table.as_str()) == self.old_name;
        let has_same_target = if was_own {
            self.is_own_table(&key.referenced_schema, &key.referenced_table)
                && self.are_same_columns(&old.referenced_columns, &key.referenced_columns)
        } else {
            let is_same_database = old.referenced_schema == key.referenced_schema
                || old.referenced_schema == SCHEMA && self.is_own_database(&key.referenced_schema);
            is_same_database
                && old.referenced_table == key.referenced_table
                && old.referenced_columns == key.referenced_columns
        };
        has_same_target
            && key.name.as_ref().is_none_or(|name| *name == old.name)
            && old.on_update == key.on_update
            && old.on_delete == key.on_delete
            && self.are_same_columns(&old.columns, &key.columns)
    }

    fn is_same_index(&self, old: &Index, index: &IndexDraft) -> bool {
        old.is_primary() == index.primary
            && (index.primary || old.is_unique() == index.unique)
            && old.parts.len() == index.columns.len()
            && old
                .parts
                .iter()
                .zip(&index.columns)
                .all(|(part, column)| self.is_same_part(part, column))
    }

    fn is_same_part(&self, part: &super::create::IndexPart, column: &str) -> bool {
        if part.is_column {
            self.is_same_column(&part.name, column)
        } else {
            part.name == column
        }
    }

    fn are_same_columns(&self, old: &[String], names: &[String]) -> bool {
        let mut pairs = old.iter().zip(names);
        old.len() == names.len() && pairs.all(|(old, name)| self.is_same_column(old, name))
    }

    fn is_same_column(&self, old: &str, name: &str) -> bool {
        let draft = self.find_draft(name);
        draft.is_some_and(|column| column.original_name.as_deref() == Some(old))
    }

    fn is_own_database(&self, schema: &str) -> bool {
        schema == SCHEMA || schema == self.database
    }

    fn is_own_table(&self, schema: &str, table: &str) -> bool {
        self.is_own_database(schema) && (table == self.draft.name || Some(table) == self.old_name)
    }

    fn kept_column(&self, old: &str) -> Option<&ColumnDraft> {
        let mut columns = self.draft.columns.iter();
        columns.find(|column| column.original_name.as_deref() == Some(old))
    }

    fn find_draft(&self, name: &str) -> Option<&ColumnDraft> {
        let mut columns = self.draft.columns.iter();
        columns
            .find(|column| column.name == name)
            .or_else(|| self.kept_column(name))
    }

    fn column(&self, name: &str) -> Result<String, AppError> {
        self.find_draft(name)
            .map(|column| quote(&column.name))
            .ok_or_else(|| refused(format!("Unknown column '{name}'")))
    }
}

fn check_names(kind: &str, wanted: Vec<&String>, known: Vec<&String>) -> Result<(), AppError> {
    let mut seen = HashSet::new();
    for name in wanted {
        if !known.contains(&name) {
            let message = format!("{kind} '{name}' does not exist");
            return Err(AppError::with_message(ErrorCode::TableChanged, message));
        }
        if !seen.insert(name) {
            return Err(ErrorCode::RequestInvalid.into());
        }
    }
    Ok(())
}

fn find_column<'a>(
    current: &'a Loaded,
    draft: &ColumnDraft,
) -> Option<(&'a StructureColumn, &'a Column)> {
    let name = draft.original_name.as_ref()?;
    let mut columns = current.structure.columns.iter();
    let mut parts = current.parts.columns.iter();
    Some((
        columns.find(|column| column.column.name == *name)?,
        parts.find(|part| part.name == *name)?,
    ))
}

fn wanted(comment: &Option<String>) -> Option<&str> {
    comment.as_deref().filter(|text| !text.is_empty())
}

fn is_same_type(old: &str, new: &str) -> bool {
    if old.contains('\'') {
        old == new
    } else {
        old.eq_ignore_ascii_case(new)
    }
}

fn is_same_default(old: &StructureColumn, wanted: &DefaultDraft) -> bool {
    match (old.default.as_deref(), wanted) {
        (None, DefaultDraft::None) => true,
        (Some(old_sql), DefaultDraft::Expression { sql }) => {
            old_sql == sql.trim() || old_sql == shown_default(old.column.kind, sql.trim())
        }
        (Some(sql), DefaultDraft::Value { text }) => {
            sql == text && !sql.starts_with(['\'', '('])
                || sql.starts_with('\'') && tokens(sql).len() == 1 && unquote(sql) == *text
                || sql
                    .strip_prefix('b')
                    .is_some_and(|bits| bits == literal(text))
        }
        _ => false,
    }
}

fn is_plain_default(sql: &str) -> bool {
    let words = tokens(sql);
    match words.as_slice() {
        [word] => {
            word.starts_with(['\'', '('])
                || word.parse::<f64>().is_ok()
                || is_moment(word)
                || matches!(
                    word.to_ascii_uppercase().as_str(),
                    "NULL" | "TRUE" | "FALSE"
                )
        }
        ["b" | "B" | "x" | "X", text] => text.starts_with('\''),
        [word, group] => is_moment(word) && group.starts_with('('),
        [word, group, "ON", "UPDATE", ..] => is_moment(word) && group.starts_with('('),
        [word, "ON", "UPDATE", ..] => is_moment(word),
        _ => false,
    }
}

fn is_moment(word: &str) -> bool {
    matches!(
        word.to_ascii_uppercase().as_str(),
        "CURRENT_TIMESTAMP" | "NOW" | "LOCALTIME" | "LOCALTIMESTAMP"
    )
}

fn keeps_values(old: &str, new: &str) -> bool {
    let (old, new) = (old.to_owned(), new.to_owned());
    if is_same_type(&old, &new) {
        return true;
    }
    let (old_base, old_arguments) = split_type(&old);
    let (new_base, new_arguments) = split_type(&new);
    let number = |arguments: &[&str], index: usize, missing: u64| {
        let argument = arguments.get(index).and_then(|text| text.parse().ok());
        argument.unwrap_or(missing)
    };
    let was_unsigned = old.to_ascii_lowercase().contains("unsigned");
    let is_unsigned = new.to_ascii_lowercase().contains("unsigned");
    let rank = |base: &str| INTEGERS.iter().position(|name| *name == base);
    if let (Some(old), Some(new)) = (rank(&old_base), rank(&new_base)) {
        return match (was_unsigned, is_unsigned) {
            (true, false) => new > old,
            (false, true) => false,
            _ => new >= old,
        };
    }
    if let (Some((old_family, old_size)), Some((new_family, new_size))) = (
        capacity(&old_base, number(&old_arguments, 0, 1)),
        capacity(&new_base, number(&new_arguments, 0, 1)),
    ) {
        let pads = matches!(new_base.as_str(), "char" | "binary") && new_base != old_base;
        let repads = new_base == "binary" && old_size != new_size;
        return old_family == new_family && new_size >= old_size && !pads && !repads;
    }
    match (old_base.as_str(), new_base.as_str()) {
        ("decimal", "decimal") => {
            let digits = |arguments: &[&str]| {
                let scale = number(arguments, 1, 0);
                (number(arguments, 0, 10).saturating_sub(scale), scale)
            };
            let (old, new) = (digits(&old_arguments), digits(&new_arguments));
            new.0 >= old.0 && new.1 >= old.1 && (was_unsigned || !is_unsigned)
        }
        ("float", "double") => was_unsigned || !is_unsigned,
        ("enum", "enum") | ("set", "set") => old_arguments
            .iter()
            .all(|value| new_arguments.contains(value)),
        ("datetime", "datetime") | ("timestamp", "timestamp") | ("time", "time") => {
            number(&new_arguments, 0, 0) >= number(&old_arguments, 0, 0)
        }
        ("bit", "bit") => number(&new_arguments, 0, 1) >= number(&old_arguments, 0, 1),
        _ => false,
    }
}

fn split_type(type_name: &str) -> (String, Vec<&str>) {
    let words = tokens(type_name);
    let base = words.first().copied().unwrap_or_default();
    let group = words.get(1).filter(|word| word.starts_with('('));
    (
        base.to_ascii_lowercase(),
        group.map(|group| list(group)).unwrap_or_default(),
    )
}

fn capacity(base: &str, length: u64) -> Option<(&'static str, u64)> {
    Some(match base {
        "char" | "varchar" => ("text", length * 4),
        "tinytext" => ("text", 255),
        "text" => ("text", 65_535),
        "mediumtext" => ("text", 16_777_215),
        "longtext" => ("text", 4_294_967_295),
        "binary" | "varbinary" => ("binary", length),
        "tinyblob" => ("binary", 255),
        "blob" => ("binary", 65_535),
        "mediumblob" => ("binary", 16_777_215),
        "longblob" => ("binary", 4_294_967_295),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_types_that_can_lose_values() {
        let cases = [
            ("int", "INT", true),
            ("int", "bigint", true),
            ("int unsigned", "int", false),
            ("int unsigned", "bigint", true),
            ("int", "bigint unsigned", false),
            ("varchar(20)", "varchar(50)", true),
            ("varchar(50)", "varchar(20)", false),
            ("varchar(20)", "text", true),
            ("varchar(20)", "char(20)", false),
            ("char(20)", "varchar(20)", true),
            ("text", "varchar(100)", false),
            ("text", "blob", false),
            ("decimal(10,2)", "decimal(12,2)", true),
            ("decimal(10,2)", "decimal(12,5)", false),
            ("enum('a','b')", "enum('b','a','c')", true),
            ("enum('a','b')", "enum('a')", false),
            ("datetime(6)", "datetime", false),
            ("datetime", "date", false),
            ("int", "varchar(20)", false),
        ];

        for (old, new, expected) in cases {
            assert_eq!(keeps_values(old, new), expected, "{old} -> {new}");
        }
    }

    #[test]
    fn accepts_only_a_type() {
        for valid in [
            "int",
            "decimal(10, 2) unsigned",
            "enum('a, )','b''c')",
            "varchar(20) CHARACTER SET latin1",
            "double precision",
        ] {
            assert!(check_type(valid).is_ok(), "{valid}");
        }
        for invalid in [
            "",
            "(3)",
            "int, DROP COLUMN a",
            "int; DROP TABLE a",
            "int -- a",
            "int NOT NULL",
            "varchar(20",
            "varchar((select 1))",
            "int /* a */",
        ] {
            assert!(check_type(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn knows_which_defaults_need_parentheses() {
        for plain in [
            "NULL",
            "'a b'",
            "-1.5",
            "now()",
            "CURRENT_TIMESTAMP",
            "current_timestamp(3) ON UPDATE current_timestamp(3)",
            "(uuid())",
            "b'101'",
        ] {
            assert!(is_plain_default(plain), "{plain}");
        }
        for expression in ["uuid()", "1 + 2", "curdate()", "'a' 'b'", "(1) + (2)"] {
            assert!(!is_plain_default(expression), "{expression}");
        }
    }
}
