use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

use bytes::BytesMut;
use futures_util::SinkExt;
use ig_core::{
    AppError, ArchiveReport, ByteSource, ErrorCode, ImportNote, ImportNoteKind, SqlImport,
    SqlImportError, SqlImportReport,
};
use tokio_postgres::{Error, error::SqlState, types::Type};

use super::{
    Entry, LARGE_OBJECTS, RawEntry,
    block::Block,
    damaged,
    input::Input,
    toc::{Header, Summary},
};
use crate::{
    postgres::{
        errors::{describe, while_querying},
        import::statement_outcome,
        script::{Script, check_target},
        session::Session,
        split::{Piece, Splitter},
    },
    transfer::{MAX_ERRORS, Saved},
};

const ROWS_BLOCK: u8 = 1;
const LARGE_OBJECTS_BLOCK: u8 = 3;
const LARGE_OBJECT_PART: usize = 256 * 1024;
const USUAL_ACCESS_METHOD: &str = "heap";
const SETTINGS: &str = "\
SELECT set_config(s.name, w.value, false)
FROM (VALUES
    ('statement_timeout', '0'), ('lock_timeout', '0'),
    ('idle_in_transaction_session_timeout', '0'), ('transaction_timeout', '0'),
    ('check_function_bodies', 'off'), ('xmloption', 'content'),
    ('client_min_messages', 'warning'), ('row_security', 'off')
) w (name, value)
JOIN pg_catalog.pg_settings s ON s.name = w.name";
const CONVERT: &str = "SELECT pg_catalog.convert_from($1, $2)";
const EXTENSION: &str = "SELECT FROM pg_catalog.pg_extension WHERE extname = $1";
const FILL_LARGE_OBJECT: &str = "SELECT pg_catalog.lo_put($1, $2, $3)";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Setting,
    Skipped(ImportNoteKind),
    Main,
    Late,
    AfterTransaction,
}

struct Restore<'a> {
    session: &'a Session,
    options: &'a SqlImport,
    report: SqlImportReport,
    saved: Saved,
    notes: Vec<ImportNote>,
    entries: Vec<Entry>,
    places: HashMap<u32, usize>,
    encoding: Option<String>,
    has_search_path: bool,
    is_in_transaction: bool,
    is_committed: bool,
    schema: String,
    access_method: String,
    not_created: HashSet<u32>,
    loaded: HashSet<usize>,
    data_left: usize,
}

struct Data<'i, 's> {
    input: &'i mut Input<'s>,
    header: Header,
}

pub async fn restore(
    session: &Session,
    options: &SqlImport,
    source: &mut dyn ByteSource,
) -> Result<SqlImportReport, AppError> {
    let started = Instant::now();
    let mut input = Input::new(source);
    let mut header = Header::read(&mut input).await?;
    let mut summary = Summary::default();
    let mut entries = Vec::new();
    while let Some(entry) = header.next_entry(&mut input).await? {
        summary.add(&entry);
        entries.push(entry);
    }
    let encoding = encoding_of(&entries);
    let entries = decode(session, entries, encoding.as_deref()).await?;
    let mut places = HashMap::new();
    for (place, entry) in entries.iter().enumerate() {
        if places.insert(entry.id, place).is_some() {
            return Err(damaged(format!("two entries have the number {}", entry.id)));
        }
    }
    let mut restore = Restore {
        session,
        options,
        report: SqlImportReport::default(),
        saved: Saved::default(),
        notes: Vec::new(),
        data_left: entries.iter().filter(|entry| entry.has_data).count(),
        has_search_path: entries.iter().any(|entry| entry.kind == "SEARCHPATH"),
        entries,
        places,
        encoding,
        is_in_transaction: false,
        is_committed: !options.transaction,
        schema: String::new(),
        access_method: USUAL_ACCESS_METHOD.to_owned(),
        not_created: HashSet::new(),
        loaded: HashSet::new(),
    };
    let mut data = Data {
        input: &mut input,
        header,
    };
    let result = restore.run(&mut data).await;
    let mut report = restore.report;
    result.map_err(|error| restore.saved.explain(error, &report))?;
    report.elapsed_ms = started.elapsed().as_millis().try_into().unwrap_or(u64::MAX);
    report.archive = Some(ArchiveReport {
        contents: summary.finish(data.header, true),
        committed: restore.is_committed,
        notes: restore.notes,
    });
    Ok(report)
}

async fn decode(
    session: &Session,
    entries: Vec<RawEntry>,
    encoding: Option<&str>,
) -> Result<Vec<Entry>, AppError> {
    let mut decoded = Vec::with_capacity(entries.len());
    for mut entry in entries {
        if let Some(encoding) = encoding {
            for text in entry.texts.iter_mut().flatten() {
                if !text.is_ascii() {
                    *text = convert(session, text, encoding).await?.into_bytes();
                }
            }
        }
        decoded.push(entry.decode()?);
    }
    Ok(decoded)
}

async fn convert(session: &Session, text: &[u8], encoding: &str) -> Result<String, AppError> {
    let row = session
        .query_typed(CONVERT, &[(&text, Type::BYTEA), (&encoding, Type::NAME)])
        .await
        .map_err(|error| damaged(describe(&error)))?;
    let row = row.first().ok_or(ErrorCode::Unexpected)?;
    row.try_get(0)
        .map_err(|_| damaged("a text is not in the encoding of the dump"))
}

fn encoding_of(entries: &[RawEntry]) -> Option<String> {
    let entry = entries.iter().find(|entry| entry.kind == "ENCODING")?;
    let definition = String::from_utf8_lossy(entry.texts[1].as_deref()?).into_owned();
    let name = definition.split('\'').nth(1)?;
    (!matches!(name, "UTF8" | "SQL_ASCII")).then(|| name.to_owned())
}

impl Role {
    fn of(entry: &Entry) -> Self {
        match entry.kind.as_str() {
            "ENCODING" | "STDSTRINGS" | "SEARCHPATH" | "DATABASE" | "<Init>" | "WARNING" => {
                Self::Setting
            }
            "ACL" | "ACL LANGUAGE" | "DEFAULT ACL" => Self::Skipped(ImportNoteKind::Privileges),
            "DATABASE PROPERTIES" => Self::Skipped(ImportNoteKind::DatabaseSettings),
            "COMMENT" | "SECURITY LABEL" if entry.tag.starts_with("DATABASE ") => {
                Self::Skipped(ImportNoteKind::DatabaseSettings)
            }
            "STATISTICS DATA" => Self::Skipped(ImportNoteKind::Statistics),
            "EVENT TRIGGER" | "MATERIALIZED VIEW DATA" => Self::Late,
            "COMMENT" | "SECURITY LABEL" if entry.tag.starts_with("EVENT TRIGGER ") => Self::Late,
            "SUBSCRIPTION" | "SUBSCRIPTION TABLE" => Self::AfterTransaction,
            "COMMENT" | "SECURITY LABEL" if entry.tag.starts_with("SUBSCRIPTION ") => {
                Self::AfterTransaction
            }
            _ => Self::Main,
        }
    }
}

impl Entry {
    fn may_fail(&self) -> bool {
        match self.kind.as_str() {
            "EXTENSION" | "PROCEDURAL LANGUAGE" => true,
            "COMMENT" | "SECURITY LABEL" => {
                let is_on = |kind| self.tag.starts_with(kind);
                is_on("EXTENSION ") || is_on("LANGUAGE ") || self.tag == "SCHEMA public"
            }
            _ => false,
        }
    }

    fn is_dropped(&self) -> bool {
        let is_kept = self.may_fail() || self.kind == "SCHEMA" && self.tag == "public";
        !is_kept && !self.drop.trim().is_empty() && !self.drop.starts_with("--")
    }

    fn has_definition(&self) -> bool {
        let is_only_comment = |line: &str| line.trim().is_empty() || line.starts_with("--");
        !self.definition.lines().all(is_only_comment)
    }

    fn is_large_object(&self) -> bool {
        matches!(self.kind.as_str(), "BLOB" | "BLOB METADATA")
    }

    fn large_objects(&self) -> Vec<u32> {
        if self.kind == "BLOB" {
            return vec![self.oid];
        }
        let lines = self.definition.lines();
        lines.filter_map(|line| line.trim().parse().ok()).collect()
    }

    fn create(&self) -> String {
        match self.kind.as_str() {
            "SCHEMA" => format!("CREATE SCHEMA IF NOT EXISTS {}", quoted(&self.tag)),
            "BLOB METADATA" => format!(
                "SELECT pg_catalog.lo_create(o) \
                FROM pg_catalog.unnest('{{{}}}'::pg_catalog.oid[]) o",
                listed(&self.large_objects())
            ),
            _ => self.definition.clone(),
        }
    }

    fn drop_if_exists(&self) -> String {
        if self.is_large_object() {
            return format!(
                "SELECT pg_catalog.lo_unlink(oid) FROM pg_catalog.pg_largeobject_metadata \
                WHERE oid = ANY ('{{{}}}'::pg_catalog.oid[])",
                listed(&self.large_objects())
            );
        }
        let mut statement = self.drop.trim().to_owned();
        if let Some(rest) = statement.strip_prefix("ALTER TABLE ")
            && !rest.starts_with("IF EXISTS ")
        {
            statement = format!("ALTER TABLE IF EXISTS {rest}");
        }
        if self.kind == "DEFAULT" || statement.starts_with("CREATE OR REPLACE VIEW") {
            return statement;
        }
        let start = if self.kind.ends_with("CONSTRAINT") {
            "DROP CONSTRAINT".to_owned()
        } else {
            format!("DROP {}", self.kind)
        };
        match statement.split_once(&start) {
            Some((before, after)) if !after.starts_with(" IF EXISTS") => {
                format!("{before}{start} IF EXISTS{after}")
            }
            _ => statement,
        }
    }
}

impl<'s> Data<'_, 's> {
    fn block(&mut self) -> Block<'_, 's> {
        Block::new(
            self.input,
            self.header.integer_size,
            self.header.compression,
        )
    }
}

impl Restore<'_> {
    async fn run(&mut self, data: &mut Data<'_, '_>) -> Result<(), AppError> {
        self.session.run(SETTINGS).await?;
        for entry in &self.entries {
            if matches!(entry.kind.as_str(), "STDSTRINGS" | "SEARCHPATH") {
                self.session.run(&entry.definition).await?;
            }
        }
        self.note_skipped();
        if self.options.transaction {
            self.session.run("BEGIN").await?;
            self.is_in_transaction = true;
        }
        if self.options.replace && self.drop_all(&[Role::Main, Role::Late]).await? {
            return Ok(());
        }
        self.expect_end(data).await?;
        if self.restore_all(Role::Main, data).await? || self.restore_all(Role::Late, data).await? {
            return Ok(());
        }
        if self.data_left > 0 {
            return Err(out_of_order("not all the data was used".to_owned()));
        }
        if self.is_in_transaction {
            let committed = self.session.batch_execute("COMMIT").await;
            self.is_in_transaction = false;
            match statement_outcome(self.session, committed)? {
                Ok(()) => {
                    self.saved.keep();
                    self.is_committed = true;
                }
                Err(message) => {
                    self.record("COMMIT".to_owned(), Err(message));
                    return Ok(());
                }
            }
            self.note_after_transaction();
        }
        if self.options.replace && self.drop_all(&[Role::AfterTransaction]).await? {
            return Ok(());
        }
        self.restore_all(Role::AfterTransaction, data).await?;
        Ok(())
    }

    async fn drop_all(&mut self, roles: &[Role]) -> Result<bool, AppError> {
        let entries = self.entries.iter().enumerate().rev();
        let mut waiting: Vec<_> = entries
            .filter(|(_, entry)| roles.contains(&Role::of(entry)) && entry.is_dropped())
            .map(|(place, _)| place)
            .collect();
        loop {
            let mut refused = Vec::new();
            for &place in &waiting {
                self.select_schema(place).await?;
                let entry = &self.entries[place];
                let label = format!("DROP {}", entry.label());
                let dropped = self.attempt(&entry.drop_if_exists()).await?;
                let is_missing = dropped.as_ref().is_err_and(is_missing);
                let is_needed = dropped.as_ref().is_err_and(is_needed);
                let outcome = statement_outcome(self.session, dropped)?;
                match outcome {
                    Err(message) if is_needed => refused.push((place, label, message)),
                    Err(_) if is_missing => drop(self.record(label, Ok(()))),
                    outcome => {
                        if self.record(label, outcome) {
                            return Ok(true);
                        }
                    }
                }
            }
            if refused.is_empty() {
                return Ok(false);
            }
            if refused.len() == waiting.len() {
                return Ok(self.record_refused(refused));
            }
            waiting = refused.into_iter().map(|(place, ..)| place).collect();
        }
    }

    fn record_refused(&mut self, refused: Vec<(usize, String, String)>) -> bool {
        for (place, label, message) in refused {
            let is_schema = self.entries[place].kind == "SCHEMA";
            let outcome = if is_schema { Ok(()) } else { Err(message) };
            if self.record(label, outcome) {
                return true;
            }
        }
        false
    }

    async fn restore_all(&mut self, role: Role, data: &mut Data<'_, '_>) -> Result<bool, AppError> {
        for place in 0..self.entries.len() {
            if Role::of(&self.entries[place]) == role && self.restore_entry(place, data).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn restore_entry(
        &mut self,
        place: usize,
        data: &mut Data<'_, '_>,
    ) -> Result<bool, AppError> {
        if self.entries[place].has_data {
            return self.load_until(place, data).await;
        }
        if !self.entries[place].has_definition() {
            return Ok(false);
        }
        self.select_schema(place).await?;
        self.select_access_method(place).await?;
        let entry = &self.entries[place];
        let label = entry.label();
        if entry.kind == "SEQUENCE SET" && self.is_without_its_object(entry) {
            let message = "skipped, because the sequence was not created";
            return Ok(self.record(label, Err(message.to_owned())));
        }
        if entry.may_fail() {
            return self.restore_extension(place).await;
        }
        let created = self.session.batch_execute(&entry.create()).await;
        let outcome = statement_outcome(self.session, created)?;
        if outcome.is_err() {
            self.not_created.insert(entry.id);
        }
        Ok(self.record(label, outcome))
    }

    async fn restore_extension(&mut self, place: usize) -> Result<bool, AppError> {
        let entry = &self.entries[place];
        let label = entry.label();
        if entry.kind == "EXTENSION" {
            let found = self
                .session
                .query_typed(EXTENSION, &[(&entry.tag, Type::NAME)])
                .await
                .map_err(|error| while_querying(&error))?;
            if !found.is_empty() {
                let name = entry.tag.clone();
                self.note(ImportNoteKind::ExtensionKept, name, None);
                return Ok(self.record(label, Ok(())));
            }
        }
        let created = self.attempt(&entry.definition).await?;
        match statement_outcome(self.session, created)? {
            Ok(()) => Ok(self.record(label, Ok(()))),
            Err(message) => {
                self.note(ImportNoteKind::NotRestored, label, Some(message));
                Ok(false)
            }
        }
    }

    async fn load_until(
        &mut self,
        place: usize,
        data: &mut Data<'_, '_>,
    ) -> Result<bool, AppError> {
        while !self.loaded.contains(&place) {
            let Some(kind) = data.input.byte_or_end().await? else {
                let label = self.entries[place].label();
                return Err(damaged(format!("the file ends before {label}")));
            };
            let id = data.input.integer(data.header.integer_size).await?;
            let found = self.next_with_data(place, id)?;
            self.loaded.insert(found);
            self.data_left -= 1;
            let entry = &self.entries[found];
            match (kind, entry.kind == LARGE_OBJECTS) {
                (ROWS_BLOCK, false) => self.load_rows(found, data).await?,
                (LARGE_OBJECTS_BLOCK, true) => self.load_large_objects(found, data).await?,
                _ => {
                    let label = entry.label();
                    return Err(damaged(format!("{label} has the wrong kind of data")));
                }
            }
            if self.must_stop() {
                return Ok(true);
            }
        }
        self.expect_end(data).await?;
        Ok(false)
    }

    fn next_with_data(&self, place: usize, id: i32) -> Result<usize, AppError> {
        let found = u32::try_from(id).ok().and_then(|id| self.places.get(&id));
        let Some(&found) = found.filter(|found| self.entries[**found].has_data) else {
            return Err(out_of_order(format!("data for the unknown entry {id}")));
        };
        let is_free = |entry: &Entry| {
            entry.has_data
                || entry.kind == "SEQUENCE SET"
                || matches!(Role::of(entry), Role::Setting | Role::Skipped(_))
        };
        if self.loaded.contains(&found)
            || found < place
            || !self.entries[place..found].iter().all(is_free)
        {
            let expected = self.entries[place].label();
            let label = self.entries[found].label();
            return Err(out_of_order(format!("{label} comes before {expected}")));
        }
        Ok(found)
    }

    async fn expect_end(&mut self, data: &mut Data<'_, '_>) -> Result<(), AppError> {
        if self.data_left == 0 && data.input.byte_or_end().await?.is_some() {
            return Err(out_of_order(
                "the file has more data than its table of contents lists".to_owned(),
            ));
        }
        Ok(())
    }

    async fn load_rows(&mut self, place: usize, data: &mut Data<'_, '_>) -> Result<(), AppError> {
        self.select_schema(place).await?;
        let mut block = data.block();
        let entry = &self.entries[place];
        let label = entry.label();
        if self.is_without_its_object(entry) {
            let message = "these rows were not loaded, because the table was not created";
            self.record(label, Err(message.to_owned()));
        } else if entry.copy.trim().is_empty() {
            self.run_inserts(&label, &mut block).await?;
        } else {
            let copied = self.copy(&entry.copy, &mut block).await?;
            let outcome = statement_outcome(self.session, copied)?;
            self.record(label, outcome);
        }
        block.skip().await
    }

    async fn copy(
        &self,
        statement: &str,
        block: &mut Block<'_, '_>,
    ) -> Result<Result<(), Error>, AppError> {
        let mut splitter = Splitter::new();
        splitter.push(statement.as_bytes());
        splitter.complete();
        let unreadable = || damaged("the COPY statement of a table is unreadable");
        let Some(Piece::Statement(found)) = splitter.next() else {
            return Err(unreadable());
        };
        let target = found.copy_target.clone().ok_or_else(unreadable)?;
        let target = String::from_utf8_lossy(&found.text[target]);
        if let Err(error) = check_target(self.session, &target).await {
            return Ok(Err(error));
        }
        let mut copy = found.sql()?.trim_end_matches(';').to_owned();
        if let Some(encoding) = &self.encoding {
            copy.push_str(&format!(" WITH (ENCODING '{encoding}')"));
        }
        let mut sink = match self.session.start_copy(&copy).await {
            Ok(sink) => sink,
            Err(error) => return Ok(Err(error)),
        };
        while let Some(part) = block.next().await? {
            if let Err(error) = sink.send(part).await {
                return Ok(Err(error));
            }
        }
        Ok(sink.as_mut().finish().await.map(drop))
    }

    async fn run_inserts(
        &mut self,
        label: &str,
        block: &mut Block<'_, '_>,
    ) -> Result<(), AppError> {
        let mut script = Script::new(block);
        while let Some(piece) = script.next().await? {
            let Piece::Statement(statement) = piece else {
                return Err(damaged(format!("{label} has more than statements")));
            };
            let sql = match &self.encoding {
                Some(encoding) => convert(self.session, &statement.text, encoding).await?,
                None => statement.sql()?.to_owned(),
            };
            let inserted = self.session.batch_execute(&sql).await;
            let outcome = statement_outcome(self.session, inserted)?;
            if self.record(label.to_owned(), outcome) {
                break;
            }
        }
        Ok(())
    }

    async fn load_large_objects(
        &mut self,
        place: usize,
        data: &mut Data<'_, '_>,
    ) -> Result<(), AppError> {
        let label = self.entries[place].label();
        let failed = |entry: &&Entry| self.not_created.contains(&entry.id);
        let entries = self.entries.iter().filter(|entry| entry.is_large_object());
        let not_created: HashSet<_> = entries
            .filter(failed)
            .flat_map(Entry::large_objects)
            .collect();
        let has_own_transaction = !self.is_in_transaction;
        if has_own_transaction {
            self.session.run("BEGIN").await?;
        }
        let mut outcome = Ok(());
        loop {
            let object = data.input.integer(data.header.integer_size).await? as u32;
            if object == 0 {
                break;
            }
            let mut block = data.block();
            if not_created.contains(&object) {
                let message =
                    format!("large object {object} was not created, so it was not filled");
                self.record(label.clone(), Err(message));
            } else if outcome.is_ok() {
                let filled = self.fill(object, &mut block).await?;
                outcome = statement_outcome(self.session, filled)?
                    .map_err(|message| format!("large object {object}: {message}"));
            }
            block.skip().await?;
        }
        if has_own_transaction {
            let end = if outcome.is_ok() {
                "COMMIT"
            } else {
                "ROLLBACK"
            };
            self.session.run(end).await?;
        }
        self.record(label, outcome);
        Ok(())
    }

    async fn fill(
        &self,
        object: u32,
        block: &mut Block<'_, '_>,
    ) -> Result<Result<(), Error>, AppError> {
        let mut waiting = BytesMut::new();
        let mut written: i64 = 0;
        loop {
            let part = block.next().await?;
            let is_last = part.is_none();
            waiting.extend_from_slice(&part.unwrap_or_default());
            if waiting.len() >= LARGE_OBJECT_PART || is_last && !waiting.is_empty() {
                let bytes = &waiting[..];
                let written_part = self
                    .session
                    .query_typed(
                        FILL_LARGE_OBJECT,
                        &[
                            (&object, Type::OID),
                            (&written, Type::INT8),
                            (&bytes, Type::BYTEA),
                        ],
                    )
                    .await;
                if let Err(error) = written_part {
                    return Ok(Err(error));
                }
                written += waiting.len() as i64;
                waiting.clear();
            }
            if is_last {
                return Ok(Ok(()));
            }
        }
    }

    async fn attempt(&self, statement: &str) -> Result<Result<(), Error>, AppError> {
        if !self.is_in_transaction {
            return Ok(self.session.batch_execute(statement).await);
        }
        self.session.run("SAVEPOINT attempt").await?;
        let done = self.session.batch_execute(statement).await;
        let end = match &done {
            Ok(()) => "RELEASE SAVEPOINT attempt",
            Err(_) => "ROLLBACK TO SAVEPOINT attempt; RELEASE SAVEPOINT attempt",
        };
        self.session.run(end).await?;
        Ok(done)
    }

    async fn select_schema(&mut self, place: usize) -> Result<(), AppError> {
        let schema = &self.entries[place].schema;
        if self.has_search_path || schema.is_empty() || *schema == self.schema {
            return Ok(());
        }
        self.schema = schema.clone();
        let path = quoted(schema);
        self.session
            .run(&format!("SET search_path = {path}, pg_catalog"))
            .await
    }

    async fn select_access_method(&mut self, place: usize) -> Result<(), AppError> {
        let method = &self.entries[place].access_method;
        if method.is_empty() || *method == self.access_method {
            return Ok(());
        }
        let setting = format!("default_table_access_method = {}", quoted(method));
        self.access_method = method.clone();
        let set = self.attempt(&format!("SET {setting}")).await?;
        if let Err(message) = statement_outcome(self.session, set)? {
            self.note(ImportNoteKind::NotRestored, setting, Some(message));
        }
        Ok(())
    }

    fn is_without_its_object(&self, entry: &Entry) -> bool {
        let mut needed = entry.dependencies.iter();
        needed.any(|id| self.not_created.contains(id))
    }

    fn note_skipped(&mut self) {
        for kind in [
            ImportNoteKind::Privileges,
            ImportNoteKind::DatabaseSettings,
            ImportNoteKind::Statistics,
        ] {
            let roles = self.entries.iter().map(Role::of);
            let count = roles.filter(|role| *role == Role::Skipped(kind)).count();
            if count > 0 {
                self.notes.push(ImportNote {
                    kind,
                    count: count as u64,
                    object: None,
                    message: None,
                });
            }
        }
    }

    fn note_after_transaction(&mut self) {
        let entries = self.entries.iter();
        let labels: Vec<_> = entries
            .filter(|entry| Role::of(entry) == Role::AfterTransaction)
            .map(Entry::label)
            .collect();
        for label in labels {
            self.note(ImportNoteKind::AfterTransaction, label, None);
        }
    }

    fn note(&mut self, kind: ImportNoteKind, object: String, message: Option<String>) {
        if self.notes.len() < MAX_ERRORS {
            self.notes.push(ImportNote {
                kind,
                count: 1,
                object: Some(object),
                message,
            });
        }
    }

    fn record(&mut self, object: String, outcome: Result<(), String>) -> bool {
        self.report.statements += 1;
        match outcome {
            Ok(()) => {
                self.saved.add();
                if !self.is_in_transaction {
                    self.saved.keep();
                }
            }
            Err(message) => {
                self.report.failed += 1;
                if self.report.errors.len() < MAX_ERRORS {
                    self.report.errors.push(SqlImportError {
                        statement: self.report.statements,
                        line: 0,
                        object: Some(object),
                        message,
                    });
                }
            }
        }
        self.must_stop()
    }

    fn must_stop(&self) -> bool {
        let SqlImport {
            stop_on_error,
            transaction,
            ..
        } = self.options;
        self.report.failed > 0 && (*stop_on_error || *transaction || self.session.is_unusable())
    }
}

fn is_missing(error: &Error) -> bool {
    let missing = [
        SqlState::UNDEFINED_COLUMN,
        SqlState::UNDEFINED_FUNCTION,
        SqlState::UNDEFINED_OBJECT,
        SqlState::UNDEFINED_TABLE,
        SqlState::INVALID_SCHEMA_NAME,
    ];
    error.code().is_some_and(|code| missing.contains(code))
}

fn is_needed(error: &Error) -> bool {
    let needed = [
        SqlState::DEPENDENT_OBJECTS_STILL_EXIST,
        SqlState::INVALID_TABLE_DEFINITION,
    ];
    error.code().is_some_and(|code| needed.contains(code))
}

fn out_of_order(message: String) -> AppError {
    AppError::with_message(ErrorCode::ArchiveOrder, message)
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn listed(objects: &[u32]) -> String {
    let objects: Vec<_> = objects.iter().map(u32::to_string).collect();
    objects.join(",")
}
