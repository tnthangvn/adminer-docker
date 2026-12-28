use std::{collections::HashSet, pin::Pin};

use bytes::Bytes;
use futures_util::TryStreamExt;
use ig_core::{
    AppError, ByteSink, ErrorCode, ExportFormat, ExportRequest, ExportScope, ExportedTable, Filter,
    LeftOut, TablePath,
};
use tokio_postgres::{CopyOutStream, types::Type};

use super::{
    archive,
    browse::collect,
    condition::{Values, where_filters},
    contents::{self, Content, Part, Reach},
    ddl::{self, Dependency},
    errors::while_querying,
    relation::Relation,
    session::Session,
};
use crate::transfer::{ONLY_FILTERED, Output};

const JSON_QUOTE: u8 = 1;
const ANY_TABLE: [&str; 5] = ["r", "p", "v", "m", "f"];
const STORED_TABLE: [&str; 2] = ["r", "p"];
const NEVER_EXPORTED: &str = "-- Not exported: owners, privileges, user mappings, \
    replica identity, storage settings of columns\n";
const BEGIN: &str = "\
BEGIN ISOLATION LEVEL REPEATABLE READ, READ ONLY;
SET LOCAL DateStyle = 'ISO';
SET LOCAL IntervalStyle = 'postgres';
SET LOCAL bytea_output = 'hex';
SET LOCAL extra_float_digits = 1";
const REFUSE_HIDDEN_ROWS: &str = "SET LOCAL row_security = off";
const PREAMBLE: &str = "\
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SET check_function_bodies = false;";

const MEMBERS: &str = "\
WITH RECURSIVE member AS (
    SELECT c.oid, w.position, 0 AS level
    FROM unnest($2::text[]) WITH ORDINALITY w (name, position)
    JOIN pg_class c ON c.relname = w.name AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
    JOIN pg_namespace n ON n.oid = c.relnamespace AND n.nspname = $1
    UNION ALL
    SELECT i.inhrelid, m.position, m.level + 1
    FROM member m
    JOIN pg_class c ON c.oid = m.oid AND c.relkind = 'p'
    JOIN pg_inherits i ON i.inhparent = m.oid
), placed AS (
    SELECT DISTINCT ON (oid) * FROM member ORDER BY oid, level DESC
)
SELECT c.oid, n.nspname, c.relname, c.relkind, p.position, p.level,
    quote_ident(n.nspname) AS schema,
    quote_ident(n.nspname) || '.' || quote_ident(c.relname) AS path
FROM placed p
JOIN pg_class c ON c.oid = p.oid
JOIN pg_namespace n ON n.oid = c.relnamespace
ORDER BY p.position, p.level, c.relname, n.nspname";

const COPIED_COLUMNS: &str = "\
SELECT quote_ident(attname) FROM pg_attribute
WHERE attrelid = $1 AND attnum > 0 AND NOT attisdropped AND attgenerated = ''
ORDER BY attnum";

const SEQUENCES: &str = "\
SELECT s.oid, n.nspname, s.relname, quote_ident(n.nspname) || '.' || quote_ident(s.relname) AS path
FROM pg_class s
JOIN pg_namespace n ON n.oid = s.relnamespace
WHERE s.relkind = 'S' AND s.oid IN (
    SELECT d.objid
    FROM pg_depend d
    WHERE d.classid = 'pg_class'::regclass AND d.refclassid = 'pg_class'::regclass
        AND d.refobjid = ANY ($1) AND d.deptype IN ('a', 'i')
    UNION ALL
    SELECT d.refobjid
    FROM pg_attrdef a
    JOIN pg_depend d ON d.classid = 'pg_attrdef'::regclass AND d.objid = a.oid
        AND d.refclassid = 'pg_class'::regclass
    WHERE a.adrelid = ANY ($1)
    UNION ALL
    SELECT unnest($2)
)
ORDER BY path";

pub struct Member {
    pub oid: u32,
    pub schema_name: String,
    pub name: String,
    pub schema: String,
    pub path: String,
    pub kind: u8,
    pub level: i32,
    pub has_structure: bool,
    pub has_data: bool,
}

pub struct Position {
    pub oid: u32,
    pub schema: String,
    pub name: String,
    pub statement: String,
}

struct Chosen<'a> {
    reach: Reach<'a>,
    members: Vec<Member>,
}

pub async fn left_out(session: &Session, scope: &ExportScope) -> Result<LeftOut, AppError> {
    session.run(BEGIN).await?;
    let Chosen { reach, members } = choose(session, scope).await?;
    let left_out = archive::left_out(session, scope, &reach, &members).await?;
    session.run("COMMIT").await?;
    Ok(left_out)
}

async fn choose<'a>(session: &Session, scope: &'a ExportScope) -> Result<Chosen<'a>, AppError> {
    let ExportScope { schema, tables, .. } = scope;
    let (reach, members) = if scope.whole_database {
        let mut members = Vec::new();
        for schema in contents::all_schemas(session).await? {
            let tables = contents::all_tables(session, &schema.name, &ANY_TABLE).await?;
            members.extend(find_members(session, &schema.name, &tables).await?);
        }
        let mut known = HashSet::new();
        members.retain(|member| known.insert(member.oid));
        (Reach::Database, members)
    } else if scope.everything {
        let tables = contents::all_tables(session, schema, &ANY_TABLE).await?;
        let members = find_members(session, schema, &tables).await?;
        (Reach::Schema(schema), members)
    } else {
        (Reach::Tables, find_members(session, schema, tables).await?)
    };
    Ok(Chosen { reach, members })
}

async fn export_archive(
    session: &Session,
    request: &ExportRequest,
    sink: &mut dyn ByteSink,
) -> Result<(), AppError> {
    let scope = &request.scope;
    let Chosen { reach, members } = choose(session, scope).await?;
    lock_tables(session, &members).await?;
    let filters = written_filters(session, &scope.schema, &scope.tables, &request.filters).await?;
    session.run(REFUSE_HIDDEN_ROWS).await?;
    let mut output = Output::new(sink);
    archive::write(session, &reach, &members, &filters, &mut output).await?;
    output.flush().await?;
    session.run("COMMIT").await
}

pub async fn export(
    session: &Session,
    request: &ExportRequest,
    sink: &mut dyn ByteSink,
) -> Result<(), AppError> {
    session.run(BEGIN).await?;
    if request.format == ExportFormat::Dump {
        return export_archive(session, request, sink).await;
    }
    let ExportScope { schema, .. } = &request.scope;
    let is_script = request.format == ExportFormat::Sql;
    let everything = if request.scope.everything {
        let kinds: &[_] = if is_script { &ANY_TABLE } else { &STORED_TABLE };
        Some(contents::all_tables(session, schema, kinds).await?)
    } else {
        None
    };
    let tables = everything.as_ref().unwrap_or(&request.scope.tables);
    let members = find_members(session, schema, tables).await?;
    lock_tables(session, &members).await?;
    let filters = written_filters(session, schema, tables, &request.filters).await?;
    let mut output = Output::new(sink);
    session.run(REFUSE_HIDDEN_ROWS).await?;
    match request.format {
        ExportFormat::Sql => {
            write_script(session, request, &members, &filters, &mut output).await?;
        }
        _ => {
            for member in members.iter().filter(|m| m.level == 0 && m.has_data) {
                output.sink.start_file(&member.name).await?;
                write_rows(session, request.format, &member.path, &filters, &mut output).await?;
                output.flush().await?;
            }
        }
    }
    output.flush().await?;
    session.run("COMMIT").await
}

async fn find_members(
    session: &Session,
    schema: &str,
    tables: &[ExportedTable],
) -> Result<Vec<Member>, AppError> {
    let names: Vec<_> = tables.iter().map(|table| table.name.as_str()).collect();
    let rows = session
        .query_typed(
            MEMBERS,
            &[(&schema, Type::TEXT), (&names, Type::TEXT_ARRAY)],
        )
        .await
        .map_err(|error| while_querying(&error))?;
    let members = collect(&rows, |row| {
        let position: i64 = row.try_get("position")?;
        let table: &ExportedTable = &tables[position as usize - 1];
        let kind: i8 = row.try_get("relkind")?;
        Ok(Member {
            oid: row.try_get("oid")?,
            schema_name: row.try_get("nspname")?,
            name: row.try_get("relname")?,
            schema: row.try_get("schema")?,
            path: row.try_get("path")?,
            kind: kind as u8,
            level: row.try_get("level")?,
            has_structure: table.structure,
            has_data: table.data,
        })
    })?;
    let is_found = |name: &str| members.iter().any(|member| member.name == name);
    match names.iter().find(|name| !is_found(name)) {
        Some(name) => {
            let message = format!("relation \"{name}\" does not exist");
            Err(AppError::with_message(ErrorCode::TableNotFound, message))
        }
        None => Ok(members),
    }
}

async fn lock_tables(session: &Session, members: &[Member]) -> Result<(), AppError> {
    let tables = members.iter().filter(|member| member.is_stored());
    let paths: Vec<_> = tables.map(|member| member.path.as_str()).collect();
    if paths.is_empty() {
        return Ok(());
    }
    session
        .run(&format!(
            "SET LOCAL lock_timeout = '5s'; LOCK TABLE {} IN ACCESS SHARE MODE",
            paths.join(", ")
        ))
        .await
}

async fn written_filters(
    session: &Session,
    schema: &str,
    tables: &[ExportedTable],
    filters: &[Filter],
) -> Result<String, AppError> {
    if filters.is_empty() {
        return Ok(String::new());
    }
    let [table] = tables else {
        return Err(ErrorCode::RequestInvalid.into());
    };
    let path = TablePath {
        database: "",
        schema,
        table: &table.name,
    };
    let relation = Relation::find(session, path).await?;
    where_filters(&relation, filters, Values::Written)
}

impl Member {
    fn is_stored(&self) -> bool {
        matches!(self.kind, b'r' | b'p')
    }
}

async fn write_rows(
    session: &Session,
    format: ExportFormat,
    path: &str,
    filters: &str,
    output: &mut Output<'_>,
) -> Result<(), AppError> {
    let delimiter = match format {
        ExportFormat::Json => return write_json(session, path, filters, output).await,
        ExportFormat::Tsv => '\t',
        _ => ',',
    };
    let copy = format!(
        "COPY (SELECT * FROM {path}{filters}) TO STDOUT \
        (FORMAT csv, HEADER, DELIMITER '{delimiter}')"
    );
    copy_out(session, &copy, output).await
}

async fn copy_out(session: &Session, copy: &str, output: &mut Output<'_>) -> Result<(), AppError> {
    let mut rows = start_copy_out(session, copy).await?;
    while let Some(row) = next_row(&mut rows).await? {
        output.write(&row).await?;
    }
    Ok(())
}

async fn write_json(
    session: &Session,
    path: &str,
    filters: &str,
    output: &mut Output<'_>,
) -> Result<(), AppError> {
    let copy = format!(
        "COPY (SELECT row_to_json(r.*) FROM {path} AS r{filters}) TO STDOUT \
        (FORMAT csv, QUOTE E'\\x01', DELIMITER E'\\x02')"
    );
    let mut rows = start_copy_out(session, &copy).await?;
    let mut separator: &[u8] = b"[\n";
    while let Some(row) = next_row(&mut rows).await? {
        output.write(separator).await?;
        for part in row.trim_ascii_end().split(|byte| *byte == JSON_QUOTE) {
            output.write(part).await?;
        }
        separator = b",\n";
    }
    let end: &[u8] = if separator == b"[\n" {
        b"[]\n"
    } else {
        b"\n]\n"
    };
    output.write(end).await
}

pub async fn start_copy_out(
    session: &Session,
    copy: &str,
) -> Result<Pin<Box<CopyOutStream>>, AppError> {
    let rows = session.copy_out(copy).await;
    rows.map(Box::pin).map_err(|error| while_querying(&error))
}

pub async fn next_row(rows: &mut Pin<Box<CopyOutStream>>) -> Result<Option<Bytes>, AppError> {
    let row = rows.try_next().await;
    row.map_err(|error| while_querying(&error))
}

async fn write_script(
    session: &Session,
    request: &ExportRequest,
    members: &[Member],
    filters: &str,
    output: &mut Output<'_>,
) -> Result<(), AppError> {
    let ExportScope {
        schema, everything, ..
    } = &request.scope;
    let reach = if *everything {
        Reach::Schema(schema)
    } else {
        Reach::Tables
    };
    let contents = contents::read(session, &reach, members).await?;
    let with_data = members.iter().filter(|m| m.has_data && m.is_stored());
    let with_data: Vec<_> = with_data.collect();

    if !request.filters.is_empty() {
        output.write(ONLY_FILTERED.as_bytes()).await?;
    }
    if !contents.parts.is_empty() {
        output.write(NEVER_EXPORTED.as_bytes()).await?;
    }
    let mut left_out = contents.left_out;
    let mut publish = Vec::new();
    for publication in contents.publications {
        if request.drop_existing {
            publish.push(unless("undefined_object", &publication.add_table));
        } else {
            left_out.push(publication.description);
        }
    }
    for object in &left_out {
        let object = object.replace(['\r', '\n'], " ");
        output
            .write(format!("-- Not exported: {object}\n").as_bytes())
            .await?;
    }
    output.statement(PREAMBLE).await?;
    if request.drop_existing {
        write_all(contents.drops, output).await?;
    }
    for schema in &contents.schemas {
        output.statement(&ddl::create_schema(schema)).await?;
    }
    let may_exist = |schema: &Option<String>| {
        request.drop_existing || members.iter().all(|m| Some(&m.schema) != schema.as_ref())
    };
    let (late, early): (Vec<_>, Vec<_>) = contents.parts.iter().partition(|part| part.needs_rows);
    let create = |part: &Part| match &part.content {
        Content::Object(schema, object) => create_dependency(object, may_exist(schema)),
        Content::Aggregate(_, definition) => vec![definition.clone()],
        Content::Relation(relation) => ddl::create_relation(relation),
    };
    let mut last = Vec::new();
    for part in &early {
        let mut statements = create(part);
        if matches!(&part.content, Content::Object(_, Dependency::Domain { .. })) {
            last.extend(statements.split_off(1));
        }
        write_all(statements, output).await?;
    }
    let objects = contents
        .parts
        .iter()
        .filter_map(|part| match &part.content {
            Content::Object(_, object) => object.own(),
            _ => None,
        });
    write_all(objects.collect(), output).await?;
    let relations = contents
        .parts
        .iter()
        .filter_map(|part| match &part.content {
            Content::Relation(relation) => Some(&**relation),
            _ => None,
        });
    let (views, tables): (Vec<_>, Vec<_>) =
        relations.partition(|relation| relation.view_definition.is_some());
    for table in &tables {
        write_all(ddl::attach_to_parents(table), output).await?;
    }

    for member in with_data.iter().filter(|member| member.level == 0) {
        let names = copied_columns(session, member.oid).await?;
        if names.is_empty() {
            continue;
        }
        let path = &member.path;
        let only = if member.kind == b'r' { "ONLY " } else { "" };
        let copy = format!("COPY {path} ({names}) FROM stdin;\n");
        output.write(copy.as_bytes()).await?;
        let copy = format!("COPY (SELECT {names} FROM {only}{path}{filters}) TO STDOUT");
        copy_out(session, &copy, output).await?;
        output.write(b"\\.\n\n").await?;
    }
    let oids: Vec<_> = with_data.iter().map(|member| member.oid).collect();
    let sequences = contents.parts.iter().filter_map(|part| match part.content {
        Content::Object(_, Dependency::Sequence { .. }) if *everything => Some(part.node.1),
        _ => None,
    });
    let sequences: Vec<_> = sequences.collect();
    for position in sequence_positions(session, &oids, &sequences).await? {
        output.statement(&position.statement).await?;
    }

    write_all(last, output).await?;
    for table in tables.iter().rev() {
        write_all(ddl::unchecked_constraints(table), output).await?;
        write_all(ddl::create_indexes(table), output).await?;
    }
    for table in &tables {
        write_all(ddl::create_triggers(table), output).await?;
        write_all(ddl::comments(table), output).await?;
    }
    for table in &tables {
        write_all(ddl::add_foreign_keys(table), output).await?;
    }
    for part in &late {
        write_all(create(part), output).await?;
    }
    for view in &views {
        write_all(ddl::create_indexes(view), output).await?;
        write_all(ddl::create_triggers(view), output).await?;
        write_all(ddl::comments(view), output).await?;
    }
    write_all(contents.comments, output).await?;
    write_all(publish, output).await
}

fn create_dependency(dependency: &Dependency, may_exist: bool) -> Vec<String> {
    let statements = dependency.create();
    if !may_exist || dependency.is_repeatable() {
        return statements;
    }
    statements
        .iter()
        .map(|statement| unless("duplicate_object", statement))
        .collect()
}

fn unless(condition: &str, statement: &str) -> String {
    let mut tag = "$create$".to_owned();
    while statement.contains(&tag) {
        tag.insert(1, '_');
    }
    format!("DO {tag} BEGIN\n{statement}\nEXCEPTION WHEN {condition} THEN NULL;\nEND {tag};")
}

async fn write_all(statements: Vec<String>, output: &mut Output<'_>) -> Result<(), AppError> {
    for statement in &statements {
        output.statement(statement).await?;
    }
    Ok(())
}

pub async fn copied_columns(session: &Session, table: u32) -> Result<String, AppError> {
    let rows = session
        .query_typed(COPIED_COLUMNS, &[(&table, Type::OID)])
        .await
        .map_err(|error| while_querying(&error))?;
    let names: Vec<String> = collect(&rows, |row| row.try_get(0))?;
    Ok(names.join(", "))
}

pub async fn sequence_positions(
    session: &Session,
    tables: &[u32],
    others: &[u32],
) -> Result<Vec<Position>, AppError> {
    let rows = session
        .query_typed(
            SEQUENCES,
            &[(&tables, Type::OID_ARRAY), (&others, Type::OID_ARRAY)],
        )
        .await
        .map_err(|error| while_querying(&error))?;
    let mut positions = Vec::new();
    let found = collect(&rows, |row| {
        Ok((
            row.try_get("oid")?,
            row.try_get::<_, String>("nspname")?,
            row.try_get::<_, String>("relname")?,
            row.try_get::<_, String>("path")?,
        ))
    })?;
    for (oid, schema, sequence, path) in found {
        let row = session
            .query_typed(&format!("SELECT last_value, is_called FROM {path}"), &[])
            .await
            .map_err(|error| while_querying(&error))?;
        for (value, is_called) in collect(&row, |row| {
            Ok((row.try_get::<_, i64>(0)?, row.try_get::<_, bool>(1)?))
        })? {
            let name = path.replace('\'', "''");
            positions.push(Position {
                oid,
                schema: schema.clone(),
                name: sequence.clone(),
                statement: format!("SELECT pg_catalog.setval('{name}', {value}, {is_called});"),
            });
        }
    }
    Ok(positions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_a_tag_that_is_not_in_the_statement() {
        let guarded = unless("duplicate_object", "CREATE TYPE t AS ENUM ('$create$')");

        assert!(guarded.starts_with("DO $_create$ BEGIN\nCREATE TYPE"));
        assert!(guarded.ends_with("\nEND $_create$;"));
    }
}
