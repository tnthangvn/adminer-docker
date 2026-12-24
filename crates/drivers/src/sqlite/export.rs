use std::{borrow::Cow, collections::HashMap, mem};

use bytes::Bytes;
use ig_core::{
    AppError, ColumnKind, ErrorCode, ExportFormat, ExportRequest, ExportedTable, Filter,
};
use rusqlite::{
    Connection, OptionalExtension, Row, params_from_iter,
    types::{Value, ValueRef},
};
use tokio::sync::mpsc::Sender;

use super::{
    browse::{TABLES, list},
    condition::{Values, where_filters},
    definition::{Definition, terminated, virtual_module},
    errors::{from_sqlite, refused},
    relation::{Relation, TableColumn},
    value::{display, literal, quote, quote_text},
};
use crate::transfer::{ONLY_FILTERED, write_csv_cell, write_json_text};

const CHUNK_BYTES: usize = 64 * 1024;
const NEVER_EXPORTED: &str = "-- Not exported: page size, encoding, journal mode, auto-vacuum, \
    results of ANALYZE\n";
const IS_KEPT: &str = ". An existing table with this name is kept as it is";
const CREATE_VIRTUAL: &str = "CREATE VIRTUAL TABLE ";
const FULL_TEXT_MODULES: [&str; 3] = ["fts3", "fts4", "fts5"];
const MODULES_WITH_ROWS: [&str; 5] = ["fts3", "fts4", "fts5", "rtree", "rtree_i32"];

const SCHEMA_PARTS: &str = "\
SELECT type, name, tbl_name, sql FROM sqlite_schema
WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'
ORDER BY rowid";

pub enum Piece {
    File(String),
    Data(Bytes),
}

pub struct Output {
    pieces: Sender<Piece>,
    buffer: Vec<u8>,
}

impl Output {
    pub fn new(pieces: Sender<Piece>) -> Self {
        Self {
            pieces,
            buffer: Vec::new(),
        }
    }

    fn start_file(&mut self, name: &str) -> Result<(), AppError> {
        self.flush()?;
        self.send(Piece::File(name.to_owned()))
    }

    fn statement(&mut self, statement: &str) -> Result<(), AppError> {
        self.write(statement)?;
        self.write("\n\n")
    }

    fn write(&mut self, text: &str) -> Result<(), AppError> {
        self.buffer.extend_from_slice(text.as_bytes());
        self.flush_when_full()
    }

    fn flush_when_full(&mut self) -> Result<(), AppError> {
        if self.buffer.len() >= CHUNK_BYTES {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), AppError> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        let data = Bytes::from(mem::take(&mut self.buffer));
        self.send(Piece::Data(data))
    }

    fn send(&self, piece: Piece) -> Result<(), AppError> {
        let sent = self.pieces.blocking_send(piece);
        sent.map_err(|_| ErrorCode::QueryCancelled.into())
    }
}

struct Member {
    name: String,
    is_view: bool,
    is_virtual: bool,
    has_structure: bool,
    has_data: bool,
}

struct Part {
    kind: String,
    name: String,
    table: String,
    sql: String,
}

pub fn export(
    connection: &Connection,
    request: &ExportRequest,
    mut output: Output,
) -> Result<(), AppError> {
    let members = find_members(connection, request)?;
    if !request.filters.is_empty() && members.len() != 1 {
        return Err(ErrorCode::RequestInvalid.into());
    }
    if request.format == ExportFormat::Sql {
        write_script(connection, request, &members, &mut output)?;
    } else {
        for member in members.iter().filter(|member| member.has_data) {
            let relation = Relation::find(connection, &member.name)?;
            output.start_file(&member.name)?;
            write_rows(connection, request, &relation, &mut output)?;
        }
    }
    output.flush()
}

fn find_members(connection: &Connection, request: &ExportRequest) -> Result<Vec<Member>, AppError> {
    let listed = list(connection, TABLES, |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let member = |name: &str, type_name: &str, has_structure, has_data| Member {
        name: name.to_owned(),
        is_view: type_name == "view",
        is_virtual: type_name == "virtual",
        has_structure,
        has_data,
    };
    if request.scope.everything {
        let is_script = request.format == ExportFormat::Sql;
        let members = listed
            .iter()
            .map(|(name, kind)| member(name, kind, true, true));
        return Ok(members.filter(|m| is_script || !m.is_view).collect());
    }
    let kinds: HashMap<_, _> = listed.into_iter().collect();
    let find = |table: &ExportedTable| {
        let name = &table.name;
        let kind = kinds.get(name).ok_or_else(|| {
            let message = format!("table \"{name}\" does not exist");
            AppError::with_message(ErrorCode::TableNotFound, message)
        })?;
        Ok(member(name, kind, table.structure, table.data))
    };
    request.scope.tables.iter().map(find).collect()
}

fn visit_rows(
    connection: &Connection,
    relation: &Relation,
    selected: &str,
    filters: &[Filter],
    mut visit: impl FnMut(&Row<'_>) -> Result<(), AppError>,
) -> Result<(), AppError> {
    let mut params: Vec<Value> = Vec::new();
    let filters = where_filters(relation, filters, Values::Bound(&mut params))?;
    let statement = format!("SELECT {selected} FROM {}{filters}", relation.path);
    let mut statement = connection.prepare(&statement).map_err(from_sqlite)?;
    let mut rows = statement
        .query(params_from_iter(params))
        .map_err(from_sqlite)?;
    while let Some(row) = rows.next().map_err(from_sqlite)? {
        visit(row)?;
    }
    Ok(())
}

fn identifiers<'a>(columns: impl Iterator<Item = &'a TableColumn>) -> Vec<String> {
    columns.map(|column| column.identifier.clone()).collect()
}

fn write_rows(
    connection: &Connection,
    request: &ExportRequest,
    relation: &Relation,
    output: &mut Output,
) -> Result<(), AppError> {
    let names: Vec<_> = relation.columns.iter().map(|c| &c.column.name).collect();
    let selected = identifiers(relation.columns.iter()).join(", ");
    if request.format == ExportFormat::Json {
        let mut separator = "[\n";
        visit_rows(connection, relation, &selected, &request.filters, |row| {
            output.write(mem::replace(&mut separator, ",\n"))?;
            for (index, name) in names.iter().enumerate() {
                output.buffer.push(if index == 0 { b'{' } else { b',' });
                write_json_text(name, &mut output.buffer);
                output.buffer.push(b':');
                write_json_value(readable_value(row, index, relation)?, &mut output.buffer);
            }
            output.write("}")
        })?;
        return output.write(if separator == "[\n" { "[]\n" } else { "\n]\n" });
    }

    let delimiter = match request.format {
        ExportFormat::Tsv => b'\t',
        _ => b',',
    };
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            output.buffer.push(delimiter);
        }
        write_csv_cell(Some(name), delimiter, &mut output.buffer);
    }
    output.write("\n")?;
    visit_rows(connection, relation, &selected, &request.filters, |row| {
        for index in 0..names.len() {
            if index > 0 {
                output.buffer.push(delimiter);
            }
            let text = written_text(readable_value(row, index, relation)?);
            write_csv_cell(text.as_deref(), delimiter, &mut output.buffer);
        }
        output.write("\n")
    })
}

fn readable_value<'a>(
    row: &'a Row<'_>,
    index: usize,
    relation: &Relation,
) -> Result<ValueRef<'a>, AppError> {
    let value = row.get_ref(index).map_err(from_sqlite)?;
    if let ValueRef::Text(bytes) = value
        && std::str::from_utf8(bytes).is_err()
    {
        let (table, column) = (&relation.path, &relation.columns[index].identifier);
        return Err(refused(format!(
            "table {table}, column {column} has text that is not UTF-8; only SQL can export it"
        )));
    }
    Ok(value)
}

fn written_text(value: ValueRef<'_>) -> Option<Cow<'_, str>> {
    match value {
        ValueRef::Text(bytes) => Some(String::from_utf8_lossy(bytes)),
        value => display(value, ColumnKind::Other, usize::MAX).map(|cell| cell.text.into()),
    }
}

fn write_json_value(value: ValueRef<'_>, output: &mut Vec<u8>) {
    let is_number = match value {
        ValueRef::Integer(_) => true,
        ValueRef::Real(number) => number.is_finite(),
        _ => false,
    };
    match written_text(value) {
        None => output.extend_from_slice(b"null"),
        Some(text) if is_number => output.extend_from_slice(text.as_bytes()),
        Some(text) => write_json_text(&text, output),
    }
}

fn write_script(
    connection: &Connection,
    request: &ExportRequest,
    members: &[Member],
    output: &mut Output,
) -> Result<(), AppError> {
    let parts = list(connection, SCHEMA_PARTS, |row| {
        Ok(Part {
            kind: row.get(0)?,
            name: row.get(1)?,
            table: row.get(2)?,
            sql: row.get(3)?,
        })
    })?;
    let created = |part: &Part| {
        let mut members = members.iter().filter(|member| member.has_structure);
        members.any(|member| member.name.eq_ignore_ascii_case(&part.table))
    };
    let mut parts: Vec<_> = parts.into_iter().filter(created).collect();
    let is_view = |member: &&Member| member.is_view;
    let (views, tables): (Vec<_>, Vec<_>) = members.iter().partition(is_view);
    let (readable, unreadable): (Vec<&Member>, Vec<&Member>) = tables.iter().partition(|table| {
        let mut parts = parts.iter();
        !table.is_virtual
            || match parts.find(|part| part.name == table.name) {
                Some(part) => has_readable_rows(&part.sql),
                None => true,
            }
    });

    if !request.filters.is_empty() {
        output.write(ONLY_FILTERED)?;
    }
    if !parts.is_empty() {
        output.write(NEVER_EXPORTED)?;
    }
    for table in &unreadable {
        let is_kept = request.drop_existing && table.has_structure;
        if is_kept || table.has_data {
            let name = quote(&table.name).replace(['\r', '\n'], " ");
            let note = if is_kept { IS_KEPT } else { "" };
            output.write(&format!(
                "-- Not exported: rows of the virtual table {name}{note}\n"
            ))?;
        }
    }
    output.statement("PRAGMA foreign_keys = OFF;")?;
    output.statement("BEGIN;")?;
    if request.drop_existing {
        for part in &mut parts {
            if unreadable.iter().any(|table| table.name == part.name)
                && let Some(rest) = part.sql.strip_prefix(CREATE_VIRTUAL)
            {
                part.sql = format!("{CREATE_VIRTUAL}IF NOT EXISTS {rest}");
            }
        }
        for (kind, members) in [("VIEW", &views), ("TABLE", &readable)] {
            for member in members.iter().filter(|member| member.has_structure) {
                let path = quote(&member.name);
                output.statement(&format!("DROP {kind} IF EXISTS {path};"))?;
            }
        }
    }
    if request.scope.everything {
        for name in ["application_id", "user_version"] {
            let value: i64 = connection
                .query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))
                .map_err(from_sqlite)?;
            if value != 0 {
                output.statement(&format!("PRAGMA {name} = {value};"))?;
            }
        }
    }
    create(&parts, "table", output)?;
    for table in readable.iter().filter(|table| table.has_data) {
        write_inserts(connection, request, table, output)?;
    }
    create(&parts, "index", output)?;
    create(&parts, "view", output)?;
    create(&parts, "trigger", output)?;
    output.write("COMMIT;\n")
}

fn create(parts: &[Part], kind: &str, output: &mut Output) -> Result<(), AppError> {
    for part in parts.iter().filter(|part| part.kind == kind) {
        output.statement(&terminated(&part.sql))?;
    }
    Ok(())
}

fn has_readable_rows(sql: &str) -> bool {
    let module = virtual_module(sql).unwrap_or_default();
    let mut compact = sql.to_ascii_lowercase();
    compact.retain(|character| !character.is_ascii_whitespace());
    let has_no_content = ["content=''", "content=\"\""];
    MODULES_WITH_ROWS
        .iter()
        .any(|known| known.eq_ignore_ascii_case(module))
        && !has_no_content.iter().any(|option| compact.contains(option))
}

fn write_inserts(
    connection: &Connection,
    request: &ExportRequest,
    member: &Member,
    output: &mut Output,
) -> Result<(), AppError> {
    let relation = Relation::find(connection, &member.name)?;
    let module = virtual_module(&relation.sql).unwrap_or_default();
    let is_full_text = FULL_TEXT_MODULES
        .iter()
        .any(|known| known.eq_ignore_ascii_case(module));
    let stored = relation.columns.iter().filter(|c| !c.column.generated);
    let mut names = identifiers(stored);
    if let Some(rowid) = relation.rowid
        && member.has_structure
        && !relation.has_alias_of_rowid()
        && (!member.is_virtual || is_full_text)
    {
        names.insert(0, rowid.to_owned());
    }
    let count = names.len();
    let names = names.join(", ");
    let start = format!("INSERT INTO {} ({names}) VALUES\n(", relation.path);
    let mut statement_bytes = 0;
    visit_rows(connection, &relation, &names, &request.filters, |row| {
        let mut values = Vec::with_capacity(count);
        for index in 0..count {
            values.push(literal(row.get_ref(index).map_err(from_sqlite)?));
        }
        let values = values.join(", ");
        if statement_bytes >= CHUNK_BYTES {
            output.write(");\n\n")?;
            statement_bytes = 0;
        }
        output.write(if statement_bytes == 0 {
            &start
        } else {
            "),\n("
        })?;
        statement_bytes += values.len() + 1;
        output.write(&values)
    })?;
    if statement_bytes > 0 {
        output.write(");\n\n")?;
    }

    let key = relation
        .definition
        .as_ref()
        .and_then(Definition::primary_key);
    if key.is_some_and(|key| key.autoincrement) {
        let position: Option<Value> = connection
            .query_row(
                "SELECT seq FROM sqlite_sequence WHERE name = ?1",
                [&member.name],
                |row| row.get(0),
            )
            .optional()
            .map_err(from_sqlite)?;
        let name = quote_text(&member.name);
        output.statement(&format!("DELETE FROM sqlite_sequence WHERE name = {name};"))?;
        if let Some(position) = position {
            let position = literal((&position).into());
            output.statement(&format!(
                "INSERT INTO sqlite_sequence (name, seq) VALUES ({name}, {position});"
            ))?;
        }
    }
    Ok(())
}
