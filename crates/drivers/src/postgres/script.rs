use std::ops::Range;

use futures_util::SinkExt;
use ig_core::{AppError, ByteSource};
use tokio_postgres::Error;

use super::{
    session::Session,
    split::{Piece, Splitter, Statement},
};
use crate::transfer::{Text, unreadable};

pub const HAS_NO_END: &str =
    "the rows of this COPY have no end (\\. on its own line), so none of them were saved";

pub struct Script<'a> {
    text: Text<'a>,
    splitter: Splitter,
    is_complete: bool,
}

impl<'a> Script<'a> {
    pub fn new(source: &'a mut dyn ByteSource) -> Self {
        Self {
            text: Text::new(source),
            splitter: Splitter::new(),
            is_complete: false,
        }
    }

    pub async fn next(&mut self) -> Result<Option<Piece>, AppError> {
        loop {
            let piece = self.splitter.next();
            if piece.is_some() || self.is_complete {
                return Ok(piece);
            }
            match self.text.next().await? {
                Some(chunk) => self.splitter.push(&chunk),
                None => {
                    self.splitter.complete();
                    self.is_complete = true;
                }
            }
        }
    }
}

impl Statement {
    pub fn sql(&self) -> Result<&str, AppError> {
        let text = &self.text[self.lead..];
        match std::str::from_utf8(text) {
            Ok(text) if !text.contains('\0') => Ok(text.trim_end()),
            _ => {
                let line = self.line;
                Err(unreadable(format!("line {line}: the text is not UTF-8")))
            }
        }
    }
}

pub fn unsupported_command(command: &str) -> String {
    format!("commands of psql are not supported: {command}")
}

pub enum Copied {
    Rows(u64),
    Refused(Error),
    CutOff,
}

pub async fn copy_in(
    session: &Session,
    statement: &Statement,
    target: Range<usize>,
    script: &mut Script<'_>,
) -> Result<Copied, AppError> {
    let target = String::from_utf8_lossy(&statement.text[target]);
    let mut copy = match check_target(session, &target).await {
        Ok(()) => session.start_copy(statement.sql()?).await,
        Err(error) => Err(error),
    };
    let end = loop {
        match script.next().await? {
            Some(Piece::CopyData(data)) => {
                if let Ok(sink) = &mut copy
                    && let Err(error) = sink.send(data).await
                {
                    copy = Err(error);
                }
            }
            end => break end,
        }
    };
    let finished = match copy {
        Ok(_) if !matches!(end, Some(Piece::CopyEnd)) => return Ok(Copied::CutOff),
        Ok(mut sink) => sink.as_mut().finish().await,
        Err(error) => Err(error),
    };
    Ok(match finished {
        Ok(rows) => Copied::Rows(rows),
        Err(error) => Copied::Refused(error),
    })
}

pub async fn check_target(session: &Session, target: &str) -> Result<(), Error> {
    let mut is_quoted = false;
    let table_end = target.find(|character| {
        is_quoted ^= character == '"';
        character == '(' && !is_quoted
    });
    let (table, columns) = target.split_at(table_end.unwrap_or(target.len()));
    let columns = columns.trim().trim_start_matches('(').trim_end_matches(')');
    let columns = if columns.is_empty() { "*" } else { columns };
    session
        .prepare(&format!("SELECT {columns} FROM {table}"))
        .await?;
    session
        .batch_execute(&format!("EXPLAIN INSERT INTO {table} SELECT"))
        .await
}
