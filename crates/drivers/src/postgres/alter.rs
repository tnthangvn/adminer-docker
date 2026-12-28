use std::collections::HashSet;

use ig_core::{
    AppError, AppliedTableChange, ApprovedTableChange, ColumnDraft, ColumnKind, ColumnTypeGroup,
    ColumnTypes, DefaultDraft, ErrorCode, ForeignKey, ForeignKeyDraft, IndexDraft, StructureColumn,
    TableChange, TableChangePreview, TableDraft, TableIndex, TableMove, TablePath,
};
use tokio_postgres::{
    Client, Error,
    error::{DbError, SqlState},
    types::Type,
};

use super::{
    browse::collect,
    ddl,
    errors::while_querying,
    structure::{self, Loaded},
};
use crate::common::{REFERENCE_ACTIONS, renames};

const BUILT_IN_TYPES: &[(&str, &[&str])] = &[
    (
        "number",
        &[
            "smallint",
            "integer",
            "bigint",
            "numeric",
            "real",
            "double precision",
        ],
    ),
    ("text", &["text", "character varying", "character"]),
    ("boolean", &["boolean"]),
    (
        "dateTime",
        &[
            "date",
            "timestamp with time zone",
            "timestamp without time zone",
            "time without time zone",
            "time with time zone",
            "interval",
        ],
    ),
    ("json", &["jsonb", "json"]),
    ("uuid", &["uuid"]),
    ("binary", &["bytea", "bit", "bit varying"]),
    ("network", &["inet", "cidr", "macaddr"]),
    (
        "geometry",
        &["point", "line", "lseg", "box", "path", "polygon", "circle"],
    ),
    (
        "range",
        &[
            "int4range",
            "int8range",
            "numrange",
            "daterange",
            "tsrange",
            "tstzrange",
        ],
    ),
    ("search", &["tsvector", "tsquery"]),
];

const CUSTOM_TYPES: &str = "\
SELECT format_type(t.oid, NULL) AS name
FROM pg_type t
JOIN pg_namespace n ON n.oid = t.typnamespace
LEFT JOIN pg_class c ON c.oid = t.typrelid
WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' AND t.typisdefined
    AND (
        t.typtype IN ('e', 'd', 'r')
        OR c.relkind = 'c'
        OR t.typtype = 'b' AND EXISTS (
            SELECT FROM pg_opclass o WHERE o.opcintype = t.oid AND o.opcdefault
        )
    )
ORDER BY name";

const DEFAULT_FUNCTIONS: &str = "\
SELECT p.oid::regproc || '()' AS name
FROM pg_proc p
JOIN pg_namespace n ON n.oid = p.pronamespace
WHERE p.pronargs = 0 AND p.prokind = 'f' AND NOT p.proretset
    AND CASE
        WHEN n.nspname = 'pg_catalog' THEN p.proname IN ('now', 'gen_random_uuid', 'uuidv7')
        ELSE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' AND (
            p.prorettype = 'uuid'::regtype
            OR p.prorettype NOT IN (
                'trigger'::regtype, 'event_trigger'::regtype, 'void'::regtype, 'record'::regtype
            ) AND NOT EXISTS (
                SELECT FROM pg_depend d
                WHERE d.classid = 'pg_proc'::regclass AND d.objid = p.oid AND d.deptype = 'e'
            )
        )
    END
ORDER BY n.nspname <> 'pg_catalog', name";

const NAME_IS_TAKEN: &str = "\
SELECT EXISTS (
    SELECT
    FROM pg_class c
    JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = $1 AND c.relname = $2
)";

const READ_LATEST: &str = "SET TRANSACTION ISOLATION LEVEL READ COMMITTED";

const IS_LOCKABLE: &str = "\
SELECT EXISTS (
    SELECT
    FROM pg_class c
    JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = $1 AND c.relname = $2 AND c.relkind IN ('r', 'p')
)";

const FIND_TYPES: &str = "\
SELECT to_regtype(t.name)::oid AS id
FROM unnest($1) WITH ORDINALITY t (name, position)
ORDER BY t.position";

const COMPARE_TYPES: &str = "\
SELECT format_type(w.type, CASE WHEN y.typtype <> 'd' THEN w.modifier END) AS name,
    y.typcollation <> 0 AS is_collatable,
    y.typtype = 'd' AS is_domain,
    COALESCE(e.typname, yb.typname) AS family,
    a.atttypmod AS old_modifier,
    COALESCE(xb.oid = yb.oid, false) AS is_same,
    yb.typcategory = 'S' OR COALESCE(k.castcontext IN ('i', 'a'), false) AS is_assignable,
    k.castcontext IS NOT NULL AS is_castable,
    yb.typname IN ('text', 'varchar') OR COALESCE(
        k.castcontext = 'i' AND yb.typname <> 'name'
            AND NOT (yb.typname = 'float4' AND xb.typname <> 'int2')
            AND NOT (yb.typname = 'float8' AND xb.typname IN ('int8', 'numeric')),
        false
    ) AS is_wider
FROM unnest($2, $3, $4) WITH ORDINALITY w (type, modifier, original_name, position)
JOIN pg_type y ON y.oid = w.type
JOIN pg_type yb ON yb.oid = COALESCE(NULLIF(y.typbasetype, 0), y.oid)
LEFT JOIN pg_type e ON e.oid = yb.typelem AND yb.typcategory = 'A'
LEFT JOIN pg_attribute a ON a.attrelid = $1 AND a.attname = w.original_name AND a.attnum > 0
    AND NOT a.attisdropped
LEFT JOIN pg_type x ON x.oid = a.atttypid
LEFT JOIN pg_type xb ON xb.oid = COALESCE(NULLIF(x.typbasetype, 0), x.oid)
LEFT JOIN pg_cast k ON k.castsource = xb.oid AND k.casttarget = yb.oid
ORDER BY w.position";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Conversion {
    Assignment,
    Cast,
    ThroughText,
}

#[derive(Clone, Debug)]
struct ColumnType {
    name: String,
    collatable: bool,
    conversion: Conversion,
    lossy: bool,
}

impl ColumnType {
    fn unchanged(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            collatable: true,
            conversion: Conversion::Assignment,
            lossy: false,
        }
    }
}

pub async fn column_types(client: &Client) -> Result<ColumnTypes, AppError> {
    let names = async |statement| {
        let rows = client
            .query_typed(statement, &[])
            .await
            .map_err(|error| while_querying(&error))?;
        collect(&rows, |row| row.try_get::<_, String>("name"))
    };
    let custom = names(CUSTOM_TYPES).await?;
    let mut default_functions = names(DEFAULT_FUNCTIONS).await?;
    default_functions.extend(["CURRENT_DATE", "CURRENT_USER"].map(str::to_owned));

    let mut groups: Vec<_> = BUILT_IN_TYPES
        .iter()
        .map(|(name, types)| ColumnTypeGroup {
            name: (*name).to_owned(),
            types: types.iter().map(|&name| name.to_owned()).collect(),
        })
        .collect();
    if !custom.is_empty() {
        groups.push(ColumnTypeGroup {
            name: "custom".to_owned(),
            types: custom,
        });
    }
    Ok(ColumnTypes {
        groups,
        default_functions,
    })
}

pub async fn preview(
    client: &Client,
    database: &str,
    schema: &str,
    change: &TableChange,
) -> Result<TableChangePreview, AppError> {
    let draft = &change.draft;
    let current = match &change.table {
        Some(table) => {
            let path = TablePath {
                database,
                schema,
                table,
            };
            Some(structure::load(client, path).await?)
        }
        None => None,
    };
    if change.table.as_ref() != Some(&draft.name) {
        let taken = client
            .query_typed_one(
                NAME_IS_TAKEN,
                &[(&schema, Type::TEXT), (&draft.name, Type::TEXT)],
            )
            .await
            .map_err(|error| while_querying(&error))?;
        if taken.get(0) {
            return Err(AppError::with_message(ErrorCode::TableExists, &draft.name));
        }
    }
    let types = resolve_types(client, current.as_ref(), &draft.columns).await?;
    let old_name = change.table.as_deref();
    match current {
        Some(current) => Plan::new(schema, old_name, draft, types).alter(&current),
        None => Plan::new(schema, old_name, draft, types).create(),
    }
}

pub async fn apply(
    client: &Client,
    database: &str,
    schema: &str,
    approved: &ApprovedTableChange,
) -> Result<AppliedTableChange, AppError> {
    run(client, READ_LATEST).await?;
    if let Some(table) = &approved.change.table {
        lock(client, schema, table).await?;
    }
    let preview = preview(client, database, schema, &approved.change).await?;
    let statements = preview.statements;
    if statements != approved.expected_statements {
        return Err(ErrorCode::TableChanged.into());
    }
    for statement in &statements {
        run(client, statement).await?;
    }
    Ok(AppliedTableChange { statements })
}

async fn lock(client: &Client, schema: &str, table: &str) -> Result<(), AppError> {
    let lockable = client
        .query_typed_one(IS_LOCKABLE, &[(&schema, Type::TEXT), (&table, Type::TEXT)])
        .await
        .map_err(|error| while_querying(&error))?;
    if lockable.get(0) {
        let path = format!("{}.{}", quote(schema), quote(table));
        run(client, &format!("LOCK TABLE {path}")).await?;
    }
    Ok(())
}

pub async fn move_tables(
    client: &Client,
    schema: &str,
    request: &TableMove,
) -> Result<(), AppError> {
    if request.tables.is_empty() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let target = quote(&request.to_schema);
    for table in &request.tables {
        let statement = format!(
            "ALTER TABLE {}.{} SET SCHEMA {target}",
            quote(schema),
            quote(table)
        );
        client.execute(&statement, &[]).await.map_err(|error| {
            let code = match error.code() {
                Some(&SqlState::UNDEFINED_TABLE) => ErrorCode::TableNotFound,
                Some(&SqlState::DUPLICATE_TABLE) => ErrorCode::TableExists,
                _ => return refused_by_database(&error),
            };
            AppError::with_message(code, table)
        })?;
    }
    Ok(())
}

pub async fn create_schema(client: &Client, schema: &str) -> Result<(), AppError> {
    run(client, &format!("CREATE SCHEMA {}", quote(schema))).await
}

pub async fn drop_schema(client: &Client, schema: &str, cascade: bool) -> Result<(), AppError> {
    let cascade = if cascade { " CASCADE" } else { "" };
    run(client, &format!("DROP SCHEMA {}{cascade}", quote(schema))).await
}

async fn run(client: &Client, statement: &str) -> Result<(), AppError> {
    client
        .execute(statement, &[])
        .await
        .map(drop)
        .map_err(|error| refused_by_database(&error))
}

fn refused_by_database(error: &Error) -> AppError {
    let mut refused = while_querying(error);
    let detail = error.as_db_error().and_then(DbError::detail);
    if let (Some(message), Some(detail)) = (&mut refused.message, detail) {
        message.push('\n');
        message.push_str(detail);
    }
    refused
}

fn refused(message: String) -> AppError {
    AppError::with_message(ErrorCode::QueryFailed, message)
}

async fn resolve_types(
    client: &Client,
    current: Option<&Loaded>,
    columns: &[ColumnDraft],
) -> Result<Vec<ColumnType>, AppError> {
    let mut types: Vec<_> = columns
        .iter()
        .map(|column| ColumnType::unchanged(&column.type_name))
        .collect();
    let changed: Vec<_> = (0..columns.len())
        .filter(|&index| {
            let column = &columns[index];
            let old = current.and_then(|current| find_column(current, column));
            old.is_none_or(|(old, _)| old.column.type_name != column.type_name)
        })
        .collect();
    if changed.is_empty() {
        return Ok(types);
    }

    let written: Vec<_> = changed
        .iter()
        .map(|&index| columns[index].type_name.as_str())
        .collect();
    let rows = client
        .query_typed(FIND_TYPES, &[(&written, Type::TEXT_ARRAY)])
        .await
        .map_err(|error| while_querying(&error))?;
    let ids = collect(&rows, |row| row.try_get::<_, Option<u32>>("id"))?;
    if let Some((name, _)) = written.iter().zip(&ids).find(|(_, id)| id.is_none()) {
        return Err(refused(format!("type \"{name}\" does not exist")));
    }
    let casts: Vec<_> = written
        .iter()
        .map(|name| format!("NULL::{name}\n"))
        .collect();
    let probe = client
        .prepare(&format!("SELECT {}", casts.join(", ")))
        .await
        .map_err(|error| while_querying(&error))?;
    let modifiers: Vec<_> = probe.columns().iter().map(|c| c.type_modifier()).collect();
    let original_names: Vec<_> = changed
        .iter()
        .map(|&index| columns[index].original_name.as_deref())
        .collect();
    let table = current.map_or(0, |current| current.oid);
    let rows = client
        .query_typed(
            COMPARE_TYPES,
            &[
                (&table, Type::OID),
                (&ids, Type::OID_ARRAY),
                (&modifiers, Type::INT4_ARRAY),
                (&original_names, Type::TEXT_ARRAY),
            ],
        )
        .await
        .map_err(|error| while_querying(&error))?;
    let mut modifiers = modifiers.into_iter();
    let resolved = rows.iter().map(|row| {
        let modifier = modifiers.next().unwrap_or(-1);
        let is_same: bool = row.get("is_same");
        let is_assignable: bool = row.get("is_assignable");
        let is_castable: bool = row.get("is_castable");
        let is_wider: bool = row.get("is_wider");
        let old_modifier: Option<i32> = row.get("old_modifier");
        let keeps_values = if is_same {
            !shrinks(row.get("family"), old_modifier.unwrap_or(-1), modifier)
        } else {
            is_wider && modifier == -1
        };
        ColumnType {
            name: row.get("name"),
            collatable: row.get("is_collatable"),
            conversion: if is_same || is_assignable {
                Conversion::Assignment
            } else if is_castable {
                Conversion::Cast
            } else {
                Conversion::ThroughText
            },
            lossy: !keeps_values || row.get("is_domain"),
        }
    });
    for (index, resolved) in changed.into_iter().zip(resolved) {
        types[index] = resolved;
    }
    Ok(types)
}

fn shrinks(family: &str, old: i32, new: i32) -> bool {
    if new == -1 || new == old {
        return false;
    }
    if old == -1 {
        return true;
    }
    match family {
        "varchar" | "bpchar" | "varbit" | "time" | "timetz" | "timestamp" | "timestamptz" => {
            new < old
        }
        "numeric" => {
            let digits = |modifier: i32| {
                let scale = (((modifier - 4) & 0x7ff) ^ 1024) - 1024;
                ((((modifier - 4) >> 16) & 0xffff) - scale, scale)
            };
            let ((old_whole, old_scale), (new_whole, new_scale)) = (digits(old), digits(new));
            new_whole < old_whole || new_scale < old_scale
        }
        _ => true,
    }
}

fn find_column<'a>(
    current: &'a Loaded,
    draft: &ColumnDraft,
) -> Option<(&'a StructureColumn, &'a ddl::Column)> {
    let name = draft.original_name.as_ref()?;
    current
        .structure
        .columns
        .iter()
        .zip(&current.relation.columns)
        .find(|(column, _)| column.column.name == *name)
}

struct Plan<'a> {
    schema: &'a str,
    old_name: Option<&'a str>,
    draft: &'a TableDraft,
    types: Vec<ColumnType>,
    path: String,
    statements: Vec<String>,
    destructive: bool,
}

impl<'a> Plan<'a> {
    fn new(
        schema: &'a str,
        old_name: Option<&'a str>,
        draft: &'a TableDraft,
        types: Vec<ColumnType>,
    ) -> Self {
        Self {
            schema,
            old_name,
            draft,
            types,
            path: format!("{}.{}", quote(schema), quote(&draft.name)),
            statements: Vec::new(),
            destructive: false,
        }
    }

    fn finish(self) -> TableChangePreview {
        TableChangePreview {
            statements: self.statements,
            destructive: self.destructive,
        }
    }

    fn push(&mut self, statement: String) {
        self.statements.push(statement);
    }

    fn alter_table(&mut self, action: &str) {
        self.push(format!("ALTER TABLE {} {action};", self.path));
    }

    fn create(mut self) -> Result<TableChangePreview, AppError> {
        let draft = self.draft;
        if draft
            .columns
            .iter()
            .any(|column| column.original_name.is_some())
        {
            return Err(ErrorCode::RequestInvalid.into());
        }
        let columns = draft.columns.iter().zip(&self.types);
        let mut relation = ddl::Relation {
            kind: "r".to_owned(),
            identifier: self.path.clone(),
            unlogged: false,
            populated: true,
            options: None,
            foreign: None,
            partition_key: None,
            view_definition: None,
            comment: wanted_comment(&draft.comment).map(literal),
            columns: columns
                .map(|(column, kind)| new_column(column, kind))
                .collect(),
            constraints: Vec::new(),
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            triggers: Vec::new(),
            partitions: Vec::new(),
            parents: Vec::new(),
            inherits: Vec::new(),
        };
        for index in draft.indexes.iter().filter(|index| index.primary) {
            let usual_name = format!("{}_pkey", draft.name);
            relation.constraints.push(ddl::Check {
                identifier: quote(index.name.as_ref().unwrap_or(&usual_name)),
                definition: format!("PRIMARY KEY ({})", self.column_list(&index.columns)?),
                valid: true,
                comment: None,
            });
        }
        self.statements.extend(ddl::create_relation(&relation));
        for index in draft.indexes.iter().filter(|index| !index.primary) {
            self.add_index(index, None)?;
        }
        for key in &draft.foreign_keys {
            self.add_foreign_key(key, None)?;
        }
        self.statements.extend(ddl::comments(&relation));
        Ok(self.finish())
    }

    fn alter(mut self, current: &Loaded) -> Result<TableChangePreview, AppError> {
        self.check_original_names(current)?;
        if self.old_name != Some(&self.draft.name) {
            self.push(format!(
                "ALTER TABLE {} RENAME TO {};",
                current.relation.identifier,
                quote(&self.draft.name)
            ));
        }
        let changed_keys = self.changed_foreign_keys(current);
        let changed_indexes = self.changed_indexes(current);
        for name in &changed_keys {
            self.alter_table(&format!("DROP CONSTRAINT {}", quote(name)));
        }
        for name in &changed_indexes {
            if find_index(current, name).is_some_and(|(_, part)| part.constraint) {
                self.alter_table(&format!("DROP CONSTRAINT {}", quote(name)));
            } else {
                self.push(format!(
                    "DROP INDEX {}.{};",
                    quote(self.schema),
                    quote(name)
                ));
            }
        }
        for name in dropped_columns(self.draft, current) {
            self.alter_table(&format!("DROP COLUMN {}", quote(name)));
            self.destructive = true;
        }
        self.rename_parts(&changed_keys, &changed_indexes);
        self.change_columns(current);

        let draft = self.draft;
        for index in &draft.indexes {
            let old = match &index.original_name {
                Some(name) if !changed_indexes.contains(&name.as_str()) => continue,
                Some(name) => find_index(current, name),
                None => None,
            };
            self.add_index(index, old)?;
        }
        for key in &draft.foreign_keys {
            let old = match &key.original_name {
                Some(name) if !changed_keys.contains(&name.as_str()) => continue,
                Some(name) => find_foreign_key(current, name),
                None => None,
            };
            self.add_foreign_key(key, old)?;
        }
        self.change_comments(current);
        Ok(self.finish())
    }

    fn check_original_names(&self, current: &Loaded) -> Result<(), AppError> {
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
        let (draft, old) = (self.draft, &current.structure);
        check(
            "column",
            draft
                .columns
                .iter()
                .filter_map(|c| c.original_name.as_ref())
                .collect(),
            old.columns.iter().map(|c| &c.column.name).collect(),
        )?;
        check(
            "index",
            draft
                .indexes
                .iter()
                .filter_map(|i| i.original_name.as_ref())
                .collect(),
            old.indexes.iter().map(|index| &index.name).collect(),
        )?;
        check(
            "constraint",
            draft
                .foreign_keys
                .iter()
                .filter_map(|k| k.original_name.as_ref())
                .collect(),
            old.foreign_keys.iter().map(|key| &key.name).collect(),
        )
    }

    fn changed_foreign_keys<'b>(&self, current: &'b Loaded) -> Vec<&'b str> {
        let keys = current.structure.foreign_keys.iter();
        keys.filter(|old| {
            let mut drafts = self.draft.foreign_keys.iter();
            let wanted = drafts.find(|key| key.original_name.as_ref() == Some(&old.name));
            wanted.is_none_or(|key| !self.is_same_foreign_key(old, key, current))
        })
        .map(|old| old.name.as_str())
        .collect()
    }

    fn changed_indexes<'b>(&self, current: &'b Loaded) -> Vec<&'b str> {
        let indexes = current.structure.indexes.iter();
        indexes
            .filter(|old| {
                let mut drafts = self.draft.indexes.iter();
                let wanted = drafts.find(|index| index.original_name.as_ref() == Some(&old.name));
                wanted.is_none_or(|index| {
                    old.primary != index.primary
                        || !old.primary && old.unique != index.unique
                        || !self.are_same_columns(&old.columns, &index.columns, current)
                })
            })
            .map(|old| old.name.as_str())
            .collect()
    }

    fn rename_parts(&mut self, changed_keys: &[&str], changed_indexes: &[&str]) {
        let draft = self.draft;
        let columns = draft
            .columns
            .iter()
            .filter_map(|column| Some((column.original_name.as_deref()?, column.name.as_str())));
        for (old, new) in renames(columns.collect()) {
            let (old, new) = (quote(&old), quote(&new));
            self.alter_table(&format!("RENAME COLUMN {old} TO {new}"));
        }
        let indexes = draft
            .indexes
            .iter()
            .filter_map(|index| Some((index.original_name.as_deref()?, index.name.as_deref()?)))
            .filter(|(old, _)| !changed_indexes.contains(old));
        for (old, new) in renames(indexes.collect()) {
            let (schema, old, new) = (quote(self.schema), quote(&old), quote(&new));
            self.push(format!("ALTER INDEX {schema}.{old} RENAME TO {new};"));
        }
        let keys = draft
            .foreign_keys
            .iter()
            .filter_map(|key| Some((key.original_name.as_deref()?, key.name.as_deref()?)))
            .filter(|(old, _)| !changed_keys.contains(old));
        for (old, new) in renames(keys.collect()) {
            let (old, new) = (quote(&old), quote(&new));
            self.alter_table(&format!("RENAME CONSTRAINT {old} TO {new}"));
        }
    }

    fn change_columns(&mut self, current: &Loaded) {
        let draft = self.draft;
        for (column, kind) in draft.columns.iter().zip(self.types.clone()) {
            match find_column(current, column) {
                Some((old, part)) => self.change_column(column, &kind, old, part),
                None => {
                    let definition = new_column(column, &kind).definition();
                    self.alter_table(&format!("ADD COLUMN {definition}"));
                }
            }
        }
    }

    fn change_column(
        &mut self,
        column: &ColumnDraft,
        kind: &ColumnType,
        old: &StructureColumn,
        part: &ddl::Column,
    ) {
        let name = quote(&column.name);
        let is_generated = !part.generated.is_empty();
        let changes_type = kind.name != old.column.type_name;
        let needs_cast = changes_type && !is_generated && kind.conversion != Conversion::Assignment;
        let changes_default = !is_generated && !is_same_default(old, &column.default);
        let had_identity = old.identity.is_some();
        let adds_identity = column.identity && !had_identity;
        let drops_default = old.default.is_some()
            && !is_generated
            && (needs_cast || adds_identity || column.default == DefaultDraft::None);

        if drops_default {
            self.alter_table(&format!("ALTER COLUMN {name} DROP DEFAULT"));
        }
        if had_identity && !column.identity {
            self.alter_table(&format!("ALTER COLUMN {name} DROP IDENTITY"));
        }
        if changes_type {
            let mut action = format!("ALTER COLUMN {name} TYPE {}", kind.name);
            if let Some(collation) = part.collation.as_ref().filter(|_| kind.collatable) {
                action.push_str(&format!(" COLLATE {collation}"));
            }
            if needs_cast {
                let through = match kind.conversion {
                    Conversion::ThroughText => "::text",
                    _ => "",
                };
                action.push_str(&format!(" USING {name}{through}::{}", kind.name));
            }
            self.alter_table(&action);
            self.destructive |= kind.lossy;
        }
        let nullable = column.nullable && !column.identity && !self.is_in_primary_key(column);
        if old.column.nullable && !nullable {
            self.alter_table(&format!("ALTER COLUMN {name} SET NOT NULL"));
        } else if !old.column.nullable && nullable {
            self.alter_table(&format!("ALTER COLUMN {name} DROP NOT NULL"));
        }
        if adds_identity {
            self.alter_table(&format!(
                "ALTER COLUMN {name} ADD GENERATED BY DEFAULT AS IDENTITY"
            ));
            self.push(format!(
                "SELECT setval(pg_get_serial_sequence({}, {}), \
                GREATEST(max({name}), 0) + 1, false) FROM {};",
                literal(&self.path),
                literal(&column.name),
                self.path
            ));
        }
        if (changes_default || needs_cast)
            && let Some(default) = default_sql(&column.default)
        {
            self.alter_table(&format!("ALTER COLUMN {name} SET DEFAULT {default}"));
        }
    }

    fn change_comments(&mut self, current: &Loaded) {
        let draft = self.draft;
        let text = wanted_comment(&draft.comment);
        if text != wanted_comment(&current.structure.comment) {
            let statement = comment_on(current.relation.object_kind(), &self.path, text);
            self.push(statement);
        }
        for column in &draft.columns {
            let old = find_column(current, column);
            let old = old.and_then(|(old, _)| wanted_comment(&old.column.comment));
            let text = wanted_comment(&column.comment);
            if text != old {
                let target = format!("{}.{}", self.path, quote(&column.name));
                self.push(comment_on("COLUMN", &target, text));
            }
        }
    }

    fn add_index(
        &mut self,
        index: &IndexDraft,
        old: Option<(&TableIndex, &ddl::Index)>,
    ) -> Result<(), AppError> {
        let columns = self.column_list(&index.columns)?;
        let was_constraint = old.is_some_and(|(_, part)| part.constraint);
        let is_constraint = index.primary || index.unique && was_constraint;
        let rest = match old {
            Some((old, part)) => match part.rest.as_deref() {
                Some(rest) if rest.is_empty() || was_constraint == is_constraint => rest,
                _ => return Err(would_lose_options("index", &old.name)),
            },
            None => "",
        };
        let name = index.name.as_ref().or(old.map(|(old, _)| &old.name));
        if is_constraint {
            let constraint = constraint_name(name);
            let kind = if index.primary {
                "PRIMARY KEY"
            } else {
                "UNIQUE"
            };
            self.alter_table(&format!("ADD {constraint}{kind} ({columns}){rest}"));
        } else {
            let unique = if index.unique { "UNIQUE " } else { "" };
            let name = name.map_or(String::new(), |name| format!("{} ", quote(name)));
            let method = old.map_or("btree", |(_, part)| part.method.as_str());
            let path = &self.path;
            self.push(format!(
                "CREATE {unique}INDEX {name}ON {path} USING {method} ({columns}){rest};"
            ));
        }
        if let (Some(name), Some(text)) = (name, old.and_then(|(_, part)| part.comment.as_ref())) {
            let target = format!("{}.{}", quote(self.schema), quote(name));
            self.push(ddl::comment_on("INDEX", &target, text));
        }
        Ok(())
    }

    fn add_foreign_key(
        &mut self,
        key: &ForeignKeyDraft,
        old: Option<(&ForeignKey, &ddl::ForeignKey)>,
    ) -> Result<(), AppError> {
        let rest = match old {
            Some((old, part)) => part
                .rest
                .as_deref()
                .ok_or_else(|| would_lose_options("constraint", &old.name))?,
            None => "",
        };
        let columns = self.column_list(&key.columns)?;
        let is_own = self.is_own_table(&key.referenced_schema, &key.referenced_table);
        let table = if is_own {
            self.path.clone()
        } else {
            let schema = quote(&key.referenced_schema);
            format!("{schema}.{}", quote(&key.referenced_table))
        };
        let referenced = if is_own {
            self.column_list(&key.referenced_columns)?
        } else {
            let names = key.referenced_columns.iter().map(|name| quote(name));
            names.collect::<Vec<_>>().join(", ")
        };
        let name = key.name.as_ref().or(old.map(|(old, _)| &old.name));
        let constraint = constraint_name(name);
        let mut action =
            format!("ADD {constraint}FOREIGN KEY ({columns}) REFERENCES {table} ({referenced})");
        for (event, wanted) in [("UPDATE", &key.on_update), ("DELETE", &key.on_delete)] {
            if !REFERENCE_ACTIONS.contains(&wanted.as_str()) {
                return Err(ErrorCode::RequestInvalid.into());
            }
            if wanted != REFERENCE_ACTIONS[0] {
                action.push_str(&format!(" ON {event} {wanted}"));
            }
        }
        self.alter_table(&format!("{action}{rest}"));
        if let (Some(name), Some(text)) = (name, old.and_then(|(_, part)| part.comment.as_ref())) {
            let target = format!("{} ON {}", quote(name), self.path);
            self.push(ddl::comment_on("CONSTRAINT", &target, text));
        }
        Ok(())
    }

    fn is_same_foreign_key(
        &self,
        old: &ForeignKey,
        key: &ForeignKeyDraft,
        current: &Loaded,
    ) -> bool {
        let was_own = old.referenced_schema == self.schema
            && Some(old.referenced_table.as_str()) == self.old_name;
        let has_same_target = if was_own {
            self.is_own_table(&key.referenced_schema, &key.referenced_table)
                && self.are_same_columns(&old.referenced_columns, &key.referenced_columns, current)
        } else {
            old.referenced_schema == key.referenced_schema
                && old.referenced_table == key.referenced_table
                && old.referenced_columns == key.referenced_columns
        };
        has_same_target
            && old.on_update == key.on_update
            && old.on_delete == key.on_delete
            && self.are_same_columns(&old.columns, &key.columns, current)
    }

    fn is_own_table(&self, schema: &str, table: &str) -> bool {
        schema == self.schema && (table == self.draft.name || Some(table) == self.old_name)
    }

    fn are_same_columns(&self, old: &[String], wanted: &[String], current: &Loaded) -> bool {
        let columns = &current.structure.columns;
        let is_same = |old: &String, wanted: &String| {
            if columns.iter().any(|column| column.column.name == *old) {
                self.find_draft(wanted)
                    .is_some_and(|column| column.original_name.as_ref() == Some(old))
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
            columns
                .iter()
                .find(|column| column.original_name.as_deref() == Some(name))
        })
    }

    fn is_in_primary_key(&self, column: &ColumnDraft) -> bool {
        let indexes = self.draft.indexes.iter();
        indexes
            .filter(|index| index.primary)
            .flat_map(|index| &index.columns)
            .any(|name| self.find_draft(name) == Some(column))
    }

    fn column_list(&self, names: &[String]) -> Result<String, AppError> {
        let columns = names.iter().map(|name| {
            self.find_draft(name)
                .map(|column| quote(&column.name))
                .ok_or_else(|| refused(format!("column \"{name}\" does not exist")))
        });
        Ok(columns.collect::<Result<Vec<_>, _>>()?.join(", "))
    }
}

fn new_column(column: &ColumnDraft, kind: &ColumnType) -> ddl::Column {
    ddl::Column {
        identifier: quote(&column.name),
        type_name: kind.name.clone(),
        options: None,
        collation: None,
        default: default_sql(&column.default),
        generated: String::new(),
        identity: column.identity.then(|| ddl::IdentitySequence {
            always: false,
            name: None,
            type_name: "bigint".to_owned(),
            options: ddl::Sequence {
                start: 1,
                increment: 1,
                min: 1,
                max: i64::MAX,
                cache: 1,
                cycle: false,
            },
        }),
        not_null: !column.nullable || column.identity,
        comment: wanted_comment(&column.comment).map(literal),
    }
}

fn find_index<'a>(current: &'a Loaded, name: &str) -> Option<(&'a TableIndex, &'a ddl::Index)> {
    let indexes = current.structure.indexes.iter();
    indexes
        .zip(&current.relation.indexes)
        .find(|(index, _)| index.name == name)
}

fn find_foreign_key<'a>(
    current: &'a Loaded,
    name: &str,
) -> Option<(&'a ForeignKey, &'a ddl::ForeignKey)> {
    let keys = current.structure.foreign_keys.iter();
    keys.zip(&current.relation.foreign_keys)
        .find(|(key, _)| key.name == name)
}

fn dropped_columns<'a>(draft: &TableDraft, current: &'a Loaded) -> Vec<&'a str> {
    let columns = current.structure.columns.iter();
    columns
        .map(|column| column.column.name.as_str())
        .filter(|name| {
            let mut kept = draft.columns.iter();
            !kept.any(|column| column.original_name.as_deref() == Some(name))
        })
        .collect()
}

fn is_same_default(old: &StructureColumn, wanted: &DefaultDraft) -> bool {
    match (old.default.as_deref(), wanted) {
        (None, DefaultDraft::None) => true,
        (Some(old), DefaultDraft::Expression { sql }) => old == sql.trim(),
        (Some(sql), DefaultDraft::Value { text }) => {
            let is_bare = matches!(old.column.kind, ColumnKind::Number | ColumnKind::Boolean);
            let written = [literal(text), format!("'{}'", text.replace('\'', "''"))];
            is_bare && sql == text
                || written
                    .iter()
                    .any(|text| sql.strip_prefix(text).is_some_and(is_cast))
        }
        _ => false,
    }
}

fn is_cast(sql: &str) -> bool {
    let is_type_character = |c: char| c.is_alphanumeric() || " _.\"[](),".contains(c);
    let name = sql.strip_prefix("::");
    sql.is_empty() || name.is_some_and(|name| name.chars().all(is_type_character))
}

fn default_sql(default: &DefaultDraft) -> Option<String> {
    match default {
        DefaultDraft::None => None,
        DefaultDraft::Value { text } => Some(literal(text)),
        DefaultDraft::Expression { sql } => Some(sql.trim().to_owned()),
    }
}

fn wanted_comment(comment: &Option<String>) -> Option<&str> {
    comment.as_deref().filter(|text| !text.is_empty())
}

fn comment_on(kind: &str, target: &str, text: Option<&str>) -> String {
    let text = text.map_or("NULL".to_owned(), literal);
    ddl::comment_on(kind, target, &text)
}

fn constraint_name(name: Option<&String>) -> String {
    name.map_or(String::new(), |name| format!("CONSTRAINT {} ", quote(name)))
}

fn would_lose_options(kind: &str, name: &str) -> AppError {
    refused(format!(
        "{kind} \"{name}\" has options that would be lost; drop it and create a new one"
    ))
}

pub fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub fn literal(text: &str) -> String {
    let quoted = text.replace('\'', "''");
    if quoted.contains('\\') {
        format!("E'{}'", quoted.replace('\\', "\\\\"))
    } else {
        format!("'{quoted}'")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_types_that_can_lose_values() {
        let numeric = |precision: i32, scale: i32| ((precision << 16) | (scale & 0x7ff)) + 4;
        let cases = [
            ("varchar", 24, 54, false),
            ("varchar", 24, -1, false),
            ("varchar", 54, 24, true),
            ("varchar", -1, 24, true),
            ("numeric", numeric(10, 2), numeric(12, 2), false),
            ("numeric", numeric(10, 2), numeric(12, 5), true),
            ("numeric", numeric(10, 2), numeric(12, 1), true),
            ("numeric", numeric(3, -2), numeric(5, 0), false),
            ("timestamptz", 6, 3, true),
            ("vector", 3, 4, true),
        ];

        for (family, old, new, expected) in cases {
            assert_eq!(shrinks(family, old, new), expected, "{family} {old} {new}");
        }
    }

    #[test]
    fn recognises_a_default_that_is_only_cast() {
        for (sql, expected) in [
            ("", true),
            ("::text", true),
            ("::public.\"Trạng thái\"", true),
            ("::character varying(20)", true),
            ("::text || 'b'::text", false),
            (" + 1", false),
        ] {
            assert_eq!(is_cast(sql), expected, "{sql}");
        }
    }

    #[test]
    fn quotes_names_and_text() {
        assert_eq!(quote(r#"a "b""#), r#""a ""b""""#);
        assert_eq!(literal("it's"), "'it''s'");
        assert_eq!(literal(r"a\'"), r"E'a\\'''");
    }
}
