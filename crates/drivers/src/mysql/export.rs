use std::{collections::HashMap, mem};

use ig_core::{AppError, ByteSink, ColumnKind, ErrorCode, ExportFormat, ExportRequest, TablePath};
use mysql_async::{Value, prelude::Queryable};
use serde::de::IgnoredAny;

use super::{
    SCHEMA,
    column::TableColumn,
    condition::{Values, where_filters},
    create::{localize, view_query, without_definer},
    errors::{refused, while_querying},
    grants::Grants,
    relation::Relation,
    session::Session,
    value::{literal, quote, text},
};
use crate::transfer::{ONLY_FILTERED, Output, write_csv_cell, write_json_text};

const INSERT_BYTES: usize = 512 * 1024;
const VIEW_IS_BROKEN: &str = "it reads something that is missing";
const IS_UNREADABLE: &str = "this account may not read its definition";
const ARE_UNSEEN: &str = "this account may not see them";
const LOSES_TRIGGERS: &str =
    ". This file drops these tables, so importing it deletes such triggers for good";
const CHECK_OPTIONS: [&str; 2] = [" WITH CASCADED CHECK OPTION", " WITH LOCAL CHECK OPTION"];
const TABLES: &str = "\
SELECT TABLE_NAME, TABLE_TYPE FROM information_schema.TABLES
WHERE TABLE_SCHEMA = ? AND TABLE_TYPE IN ('BASE TABLE', 'SYSTEM VERSIONED', 'SEQUENCE', 'VIEW')
ORDER BY TABLE_NAME";
const TRIGGERS: &str = "\
SELECT TRIGGER_NAME, EVENT_OBJECT_TABLE FROM information_schema.TRIGGERS
WHERE EVENT_OBJECT_SCHEMA = ?
ORDER BY EVENT_OBJECT_TABLE, ACTION_TIMING, EVENT_MANIPULATION, ACTION_ORDER";
const ROUTINES: &str = "\
SELECT ROUTINE_NAME, ROUTINE_TYPE FROM information_schema.ROUTINES
WHERE ROUTINE_SCHEMA = ? ORDER BY ROUTINE_TYPE, ROUTINE_NAME";
const EVENTS: &str = "\
SELECT EVENT_NAME, 'EVENT' FROM information_schema.EVENTS
WHERE EVENT_SCHEMA = ? ORDER BY EVENT_NAME";
const NEVER_EXPORTED: &str = "-- Not exported: definers, privileges, settings of the database\n";
const PREAMBLE: &str = "\
SET NAMES utf8mb4;
SET @old_sql_mode = @@sql_mode, @old_time_zone = @@time_zone,
    @old_foreign_key_checks = @@foreign_key_checks,
    @old_collation = @@collation_connection;
SET sql_mode = 'NO_AUTO_VALUE_ON_ZERO', time_zone = '+00:00', foreign_key_checks = 0;";
const PLAIN_SETTINGS: &str = "\
SET sql_mode = 'NO_AUTO_VALUE_ON_ZERO', time_zone = '+00:00', \
collation_connection = @old_collation;";
const END: &str = "\
SET sql_mode = @old_sql_mode, time_zone = @old_time_zone,
    foreign_key_checks = @old_foreign_key_checks, collation_connection = @old_collation;";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Table,
    Versioned,
    View,
    Sequence,
}

struct Member {
    name: String,
    kind: Kind,
    has_structure: bool,
    has_data: bool,
}

impl Member {
    fn is_stored(&self) -> bool {
        matches!(self.kind, Kind::Table | Kind::Versioned)
    }
}

#[derive(Default)]
struct Contents {
    left_out: Vec<String>,
    drops: Vec<String>,
    tables: Vec<String>,
    programs: Vec<Program>,
    views: Vec<View>,
    events: Vec<Program>,
}

struct Program {
    drop: Option<String>,
    settings: String,
    definition: String,
}

struct View {
    name: String,
    collation: Option<String>,
    definition: String,
    sources: Vec<String>,
}

pub async fn export(
    session: &mut Session,
    database: &str,
    request: &ExportRequest,
    sink: &mut dyn ByteSink,
) -> Result<(), AppError> {
    let is_script = request.format == ExportFormat::Sql;
    session
        .run("SET SESSION TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .await?;
    session.run("SET net_write_timeout = 3600").await?;
    if is_script {
        session.run("SET time_zone = '+00:00'").await?;
    }
    session
        .run("START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY")
        .await?;
    let all = find_tables(session, database).await?;
    let members = chosen(&all, request)?;
    for member in members.iter().filter(|member| member.is_stored()) {
        let hold = format!("SELECT 1 FROM {} LIMIT 0", quote(&member.name));
        session.run(&hold).await?;
    }
    let mut sources = Vec::new();
    for member in members.iter().filter(|member| member.has_data) {
        if is_script && !member.is_stored() {
            continue;
        }
        let path = TablePath {
            database,
            schema: SCHEMA,
            table: &member.name,
        };
        let relation = Relation::find(session, path).await?;
        let filters = where_filters(&relation, &request.filters, Values::Written)?;
        sources.push((member, relation, filters));
    }

    let mut output = Output::new(sink);
    if is_script {
        let contents = read_contents(session, database, &all, &members, request).await?;
        if !request.filters.is_empty() {
            output.write(ONLY_FILTERED.as_bytes()).await?;
        }
        write_start(&contents, &mut output).await?;
        for (member, relation, filters) in &sources {
            write_inserts(session, &member.name, relation, filters, &mut output).await?;
        }
        write_programs(&contents, &mut output).await?;
    } else {
        for (member, relation, filters) in &sources {
            output.sink.start_file(&member.name).await?;
            write_rows(
                session,
                request.format,
                &member.name,
                relation,
                filters,
                &mut output,
            )
            .await?;
            output.flush().await?;
        }
    }
    output.flush().await?;
    session.run("COMMIT").await
}

async fn find_tables(
    session: &mut Session,
    database: &str,
) -> Result<Vec<(String, Kind)>, AppError> {
    let rows = session
        .query::<2>(TABLES, vec![Value::from(database)])
        .await?;
    let tables = rows.into_iter().filter_map(|[name, kind]| {
        let kind = match kind.as_deref() {
            Some("VIEW") => Kind::View,
            Some("SEQUENCE") => Kind::Sequence,
            Some("SYSTEM VERSIONED") => Kind::Versioned,
            _ => Kind::Table,
        };
        Some((name?, kind))
    });
    Ok(tables.collect())
}

fn chosen(all: &[(String, Kind)], request: &ExportRequest) -> Result<Vec<Member>, AppError> {
    let scope = &request.scope;
    let is_script = request.format == ExportFormat::Sql;
    let members: Vec<_> = if scope.everything {
        all.iter()
            .map(|(name, kind)| Member {
                name: name.clone(),
                kind: *kind,
                has_structure: true,
                has_data: true,
            })
            .filter(|member| member.is_stored() || is_script && member.kind == Kind::View)
            .collect()
    } else {
        let find = |name: &str| {
            let found = all.iter().find(|(other, _)| other == name);
            found
                .map(|(_, kind)| *kind)
                .filter(|kind| *kind != Kind::Sequence)
        };
        let members = scope.tables.iter().map(|table| {
            let kind = find(&table.name).ok_or_else(|| {
                let message = format!("Table '{}' doesn't exist", table.name);
                AppError::with_message(ErrorCode::TableNotFound, message)
            })?;
            Ok(Member {
                name: table.name.clone(),
                kind,
                has_structure: table.structure,
                has_data: table.data,
            })
        });
        members.collect::<Result<_, AppError>>()?
    };
    if !request.filters.is_empty() && members.len() != 1 {
        return Err(ErrorCode::RequestInvalid.into());
    }
    Ok(members)
}

async fn read_contents(
    session: &mut Session,
    database: &str,
    all: &[(String, Kind)],
    members: &[Member],
    request: &ExportRequest,
) -> Result<Contents, AppError> {
    let everything = request.scope.everything;
    let replaces = request.drop_existing;
    let mut contents = Contents::default();
    let mut tables = Vec::new();
    let mut sequences = Vec::new();
    for member in members.iter().filter(|member| member.has_structure) {
        let path = quote(&member.name);
        if member.kind == Kind::View {
            match read_view(session, database, &member.name).await? {
                Ok(mut view) => {
                    if replaces {
                        let replace = "CREATE OR REPLACE ";
                        view.definition = view.definition.replacen("CREATE ", replace, 1);
                    }
                    contents.views.push(view);
                }
                Err(reason) => contents.left_out.push(format!("view {path}, {reason}")),
            }
            continue;
        }
        let mut shown = session.show(&format!("SHOW CREATE TABLE {path}")).await?;
        let definition = shown.remove("create table").ok_or(ErrorCode::Unexpected)?;
        let (definition, used) = localize(&definition, database);
        if replaces {
            let drop = format!("DROP TABLE IF EXISTS {path};");
            contents.drops.push(drop);
        }
        tables.push(format!("{definition};"));
        sequences.extend(used);
        if member.kind == Kind::Versioned && member.has_data {
            let left_out = format!("history of the rows of table {path}");
            contents.left_out.push(left_out);
        }
    }
    let used = all
        .iter()
        .filter(|(name, kind)| *kind == Kind::Sequence && (everything || sequences.contains(name)));
    for (name, _) in used {
        let path = quote(name);
        if replaces {
            let drop = format!("DROP SEQUENCE IF EXISTS {path};");
            contents.drops.push(drop);
        }
        let mut shown = session
            .show(&format!("SHOW CREATE SEQUENCE {path}"))
            .await?;
        let definition = shown.remove("create table").ok_or(ErrorCode::Unexpected)?;
        contents.tables.push(format!("{definition};"));
        let next = session
            .query::<1>(
                &format!("SELECT next_not_cached_value FROM {path}"),
                Vec::new(),
            )
            .await?;
        if let Some(next) = next.into_iter().flatten().flatten().next() {
            contents
                .tables
                .push(format!("DO SETVAL({path}, {next}, 0);"));
        }
    }
    contents.tables.extend(tables);
    contents.views = in_order(mem::take(&mut contents.views));

    let grants = Grants::read(session, database).await?;
    let with_triggers = members
        .iter()
        .filter(|member| member.has_structure && member.is_stored());
    let (with_triggers, mut unseen): (Vec<_>, Vec<_>) = with_triggers
        .map(|member| member.name.as_str())
        .partition(|table| grants.shows_triggers(table));
    for (name, table) in named(session, TRIGGERS, database).await? {
        let Some(table) = with_triggers.iter().find(|name| **name == table) else {
            continue;
        };
        let program = read_program(session, "TRIGGER", &name, &mut contents.left_out).await?;
        if program.is_none() && !unseen.contains(table) {
            unseen.push(table);
        }
        contents.programs.extend(program);
    }
    if !unseen.is_empty() {
        let unseen: Vec<_> = unseen.into_iter().map(quote).collect();
        let consequence = if replaces { LOSES_TRIGGERS } else { "" };
        contents.left_out.push(format!(
            "triggers of {}, {ARE_UNSEEN}{consequence}",
            unseen.join(", ")
        ));
    }
    if everything {
        if !grants.shows_routines() {
            let left_out = format!("functions and procedures, {ARE_UNSEEN}");
            contents.left_out.push(left_out);
        }
        if !grants.shows_events() {
            contents.left_out.push(format!("events, {ARE_UNSEEN}"));
        }
        for (name, kind) in named(session, ROUTINES, database).await? {
            let path = quote(&name);
            if !matches!(kind.as_str(), "FUNCTION" | "PROCEDURE") {
                let left_out = format!("{} {path}", kind.to_lowercase());
                contents.left_out.push(left_out);
                continue;
            }
            let mut program = read_program(session, &kind, &name, &mut contents.left_out).await?;
            if let Some(program) = program.as_mut().filter(|_| replaces) {
                program.drop = Some(format!("DROP {kind} IF EXISTS {path};"));
            }
            contents.programs.extend(program);
        }
        for (name, kind) in named(session, EVENTS, database).await? {
            let mut program = read_program(session, &kind, &name, &mut contents.left_out).await?;
            if let Some(program) = program.as_mut().filter(|_| replaces) {
                program.drop = Some(format!("DROP EVENT IF EXISTS {};", quote(&name)));
            }
            contents.events.extend(program);
        }
    }
    Ok(contents)
}

async fn read_view(
    session: &mut Session,
    database: &str,
    name: &str,
) -> Result<Result<View, &'static str>, AppError> {
    let path = quote(name);
    let mut shown = show_definition(session, "VIEW", &path).await?;
    let Some(definition) = shown.remove("create view") else {
        return Ok(Err(IS_UNREADABLE));
    };
    let (definition, sources) = localize(&without_definer(&definition), database);
    let query = view_query(&definition).unwrap_or_default();
    let mut options = CHECK_OPTIONS.iter();
    let query = options.find_map(|option| query.strip_suffix(option));
    let query = query.or(view_query(&definition)).unwrap_or_default();
    for probe in [
        format!("SELECT 1 FROM {path} LIMIT 0"),
        format!("SELECT 1 FROM ({query}) AS probe LIMIT 0"),
    ] {
        match session.run(&probe).await {
            Ok(()) => {
                return Ok(Ok(View {
                    name: name.to_owned(),
                    collation: shown.remove("collation_connection"),
                    definition,
                    sources,
                }));
            }
            Err(error) if error.code == ErrorCode::ConnectionLost => return Err(error),
            Err(_) => {}
        }
    }
    Ok(Err(VIEW_IS_BROKEN))
}

async fn show_definition(
    session: &mut Session,
    kind: &str,
    path: &str,
) -> Result<HashMap<String, String>, AppError> {
    let shown = session.show(&format!("SHOW CREATE {kind} {path}")).await;
    match shown {
        Err(error) if error.code != ErrorCode::ConnectionLost => Ok(HashMap::new()),
        shown => shown,
    }
}

async fn named(
    session: &mut Session,
    query: &str,
    database: &str,
) -> Result<Vec<(String, String)>, AppError> {
    let rows = session
        .query::<2>(query, vec![Value::from(database)])
        .await?;
    let pairs = rows.into_iter().filter_map(|[name, other]| name.zip(other));
    Ok(pairs.collect())
}

async fn read_program(
    session: &mut Session,
    kind: &str,
    name: &str,
    left_out: &mut Vec<String>,
) -> Result<Option<Program>, AppError> {
    let path = quote(name);
    let mut shown = show_definition(session, kind, &path).await?;
    let kind = kind.to_lowercase();
    let definition = shown
        .remove(&format!("create {kind}"))
        .or_else(|| shown.remove("sql original statement"));
    let Some(definition) = definition else {
        left_out.push(format!("{kind} {path}, {IS_UNREADABLE}"));
        return Ok(None);
    };
    let definition = without_definer(&definition);
    let definition = definition.trim_end_matches([';', ' ', '\n', '\r', '\t']);
    Ok(Some(Program {
        drop: None,
        settings: settings(&shown),
        definition: definition.to_owned(),
    }))
}

fn settings(shown: &HashMap<String, String>) -> String {
    let settings = ["sql_mode", "time_zone", "collation_connection"];
    let settings = settings.iter().filter_map(|name| {
        let value = shown.get(*name)?;
        Some(format!("{name} = {}", literal(value)))
    });
    let settings: Vec<_> = settings.collect();
    format!("SET {};", settings.join(", "))
}

fn in_order(mut waiting: Vec<View>) -> Vec<View> {
    let mut ordered = Vec::with_capacity(waiting.len());
    while !waiting.is_empty() {
        let is_ready = |view: &View| {
            let mut sources = view.sources.iter();
            sources.all(|source| {
                *source == view.name || waiting.iter().all(|other| other.name != *source)
            })
        };
        let index = waiting.iter().position(is_ready).unwrap_or(0);
        ordered.push(waiting.remove(index));
    }
    ordered
}

async fn write_start(contents: &Contents, output: &mut Output<'_>) -> Result<(), AppError> {
    if !contents.tables.is_empty() || !contents.views.is_empty() || !contents.programs.is_empty() {
        output.write(NEVER_EXPORTED.as_bytes()).await?;
    }
    for object in &contents.left_out {
        let object = object.replace(['\r', '\n'], " ");
        output
            .write(format!("-- Not exported: {object}\n").as_bytes())
            .await?;
    }
    output.statement(PREAMBLE).await?;
    for statement in contents.drops.iter().chain(&contents.tables) {
        output.statement(statement).await?;
    }
    Ok(())
}

async fn write_programs(contents: &Contents, output: &mut Output<'_>) -> Result<(), AppError> {
    write_delimited(&contents.programs, output).await?;
    for view in &contents.views {
        if let Some(collation) = &view.collation {
            let set = format!("SET collation_connection = {};", literal(collation));
            output.statement(&set).await?;
        }
        output.statement(&format!("{};", view.definition)).await?;
    }
    write_delimited(&contents.events, output).await?;
    output.statement(END).await
}

async fn write_delimited(programs: &[Program], output: &mut Output<'_>) -> Result<(), AppError> {
    for program in programs {
        if let Some(drop) = &program.drop {
            output.statement(drop).await?;
        }
        output.statement(&program.settings).await?;
        let definition = &program.definition;
        output
            .statement(&format!("DELIMITER ;;\n{definition}\n;;\nDELIMITER ;"))
            .await?;
    }
    if !programs.is_empty() {
        output.statement(PLAIN_SETTINGS).await?;
    }
    Ok(())
}

async fn write_inserts(
    session: &mut Session,
    name: &str,
    relation: &Relation,
    filters: &str,
    output: &mut Output<'_>,
) -> Result<(), AppError> {
    let columns = relation.columns.iter().filter(|c| !c.column.generated);
    let columns: Vec<_> = columns.collect();
    let names: Vec<_> = columns.iter().map(|c| c.identifier.as_str()).collect();
    let suspects = suspects(&columns);
    let selected: Vec<_> = columns
        .iter()
        .map(|column| column.dumped())
        .chain(suspects.iter().map(|(_, lost)| lost.clone()))
        .collect();
    let query = format!(
        "SELECT {} FROM {}{filters}",
        selected.join(", "),
        relation.path
    );
    let insert = format!(
        "INSERT INTO {} ({}) VALUES\n",
        quote(name),
        names.join(", ")
    );
    let mut rows = session
        .conn
        .exec_iter(query, ())
        .await
        .map_err(|error| while_querying(&error))?;
    let mut length = 0;
    let mut line = Vec::new();
    while let Some(row) = rows.next().await.map_err(|error| while_querying(&error))? {
        line.clear();
        if length == 0 {
            line.extend_from_slice(insert.as_bytes());
        } else {
            line.extend_from_slice(b",\n");
        }
        line.push(b'(');
        let mut values = row.unwrap_raw();
        let lost = values.split_off(columns.len());
        let mut originals = HashMap::new();
        for ((index, _), lost) in suspects.iter().zip(lost) {
            if let Some(Value::Bytes(digits)) = lost {
                originals.insert(*index, digits);
            }
        }
        for (index, (value, column)) in values.into_iter().zip(&columns).enumerate() {
            if index > 0 {
                line.extend_from_slice(b", ");
            }
            let value = value.unwrap_or(Value::NULL);
            if let Some(digits) = originals.get(&index) {
                line.extend_from_slice(b"0x");
                line.extend_from_slice(digits);
            } else if is_unreadable(&value) && column.is_characters() {
                return Err(cannot_convert(name, &column.column.name));
            } else {
                column.write_dumped(value, &mut line);
            }
        }
        line.push(b')');
        length += line.len();
        if length > INSERT_BYTES {
            line.extend_from_slice(b";\n\n");
            length = 0;
        }
        output.write(&line).await?;
    }
    if length > 0 {
        output.write(b";\n\n").await?;
    }
    Ok(())
}

async fn write_rows(
    session: &mut Session,
    format: ExportFormat,
    name: &str,
    relation: &Relation,
    filters: &str,
    output: &mut Output<'_>,
) -> Result<(), AppError> {
    let columns: Vec<_> = relation.columns.iter().map(|c| &c.column).collect();
    let is_json = format == ExportFormat::Json;
    let delimiter = if format == ExportFormat::Tsv {
        b'\t'
    } else {
        b','
    };
    let mut line = Vec::new();
    if !is_json {
        let names = columns.iter().map(|column| Some(column.name.as_str()));
        write_line(names, delimiter, &mut line);
        output.write(&line).await?;
    }
    let all: Vec<_> = relation.columns.iter().collect();
    let suspects = suspects(&all);
    let selected = all.iter().map(|column| column.exported_text());
    let selected = selected.chain(suspects.iter().map(|(_, lost)| lost.clone()));
    let query = format!(
        "SELECT {} FROM {}{filters}",
        selected.collect::<Vec<_>>().join(", "),
        relation.path
    );
    let mut rows = session
        .conn
        .exec_iter(query, ())
        .await
        .map_err(|error| while_querying(&error))?;
    let mut is_first = true;
    while let Some(row) = rows.next().await.map_err(|error| while_querying(&error))? {
        let mut values = row.unwrap_raw();
        let lost = values.split_off(columns.len());
        let mut lost = suspects.iter().zip(lost).filter_map(|((index, _), lost)| {
            let is_lost = !matches!(lost, None | Some(Value::NULL));
            is_lost.then_some(*index)
        });
        let unreadable = values.iter().flatten().position(is_unreadable);
        if let Some(index) = lost.next().or(unreadable) {
            return Err(cannot_convert(name, &columns[index].name));
        }
        let cells = values.into_iter();
        let cells: Vec<_> = cells.map(|value| value.and_then(text)).collect();
        line.clear();
        if is_json {
            line.extend_from_slice(if is_first { b"[\n" } else { b",\n" });
            for (index, (cell, column)) in cells.iter().zip(&columns).enumerate() {
                line.push(if index == 0 { b'{' } else { b',' });
                write_json_text(&column.name, &mut line);
                line.push(b':');
                write_json_cell(cell.as_deref(), column.kind, &mut line);
            }
            line.push(b'}');
        } else {
            write_line(cells.iter().map(Option::as_deref), delimiter, &mut line);
        }
        is_first = false;
        output.write(&line).await?;
    }
    match (is_json, is_first) {
        (false, _) => Ok(()),
        (true, true) => output.write(b"[]\n").await,
        (true, false) => output.write(b"\n]\n").await,
    }
}

fn suspects(columns: &[&TableColumn]) -> Vec<(usize, String)> {
    let columns = columns.iter().enumerate();
    columns
        .filter_map(|(index, column)| Some((index, column.lost_text()?)))
        .collect()
}

fn is_unreadable(value: &Value) -> bool {
    matches!(value, Value::Bytes(bytes) if std::str::from_utf8(bytes).is_err())
}

fn cannot_convert(table: &str, column: &str) -> AppError {
    refused(format!(
        "Column '{column}' of table '{table}' has text that cannot be written as UTF-8"
    ))
}

fn write_line<'a>(cells: impl Iterator<Item = Option<&'a str>>, delimiter: u8, line: &mut Vec<u8>) {
    for (index, cell) in cells.enumerate() {
        if index > 0 {
            line.push(delimiter);
        }
        write_csv_cell(cell, delimiter, line);
    }
    line.push(b'\n');
}

fn write_json_cell(cell: Option<&str>, kind: ColumnKind, line: &mut Vec<u8>) {
    use ColumnKind::{Boolean, Json, Number};
    match cell {
        None => line.extend_from_slice(b"null"),
        Some(text)
            if matches!(kind, Boolean | Json | Number)
                && serde_json::from_str::<IgnoredAny>(text).is_ok() =>
        {
            line.extend_from_slice(text.as_bytes());
        }
        Some(text) => write_json_text(text, line),
    }
}
