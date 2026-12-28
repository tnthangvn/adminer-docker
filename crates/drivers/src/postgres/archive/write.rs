use chrono::{Datelike, NaiveDateTime, Timelike};
use flate2::{Compress, Compression as Level, FlushCompress, Status};
use ig_core::{AppError, ErrorCode};

use crate::transfer::{ARCHIVE_START, Output};

const VERSION: [u8; 3] = [1, 14, 0];
const INTEGER_SIZE: u8 = 4;
const OFFSET_SIZE: u8 = 8;
const CUSTOM_FORMAT: u8 = 1;
const DAYLIGHT_SAVING_UNKNOWN: i32 = -1;
const LEVEL: u32 = 6;
const PART_BYTES: usize = 64 * 1024;
const OFFSET_NOT_SET: u8 = 1;
const OFFSET_NO_DATA: u8 = 3;

pub struct Start<'a> {
    pub time: NaiveDateTime,
    pub database: &'a str,
    pub server_version: &'a str,
    pub entries: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    PreData = 2,
    Data = 3,
    PostData = 4,
}

pub struct Item {
    pub kind: String,
    pub tag: String,
    pub section: Section,
    pub node: (u32, u32),
    pub schema: Option<String>,
    pub access_method: Option<String>,
    pub definition: String,
    pub drop: String,
    pub copy: String,
    pub needs: Vec<u32>,
    pub has_data: bool,
}

pub struct Packer {
    state: Compress,
    part: Vec<u8>,
}

pub fn integer(value: i32) -> [u8; 5] {
    let [a, b, c, d] = value.unsigned_abs().to_le_bytes();
    [u8::from(value < 0), a, b, c, d]
}

fn count(value: usize) -> Result<[u8; 5], AppError> {
    let value = i32::try_from(value)
        .map_err(|_| AppError::with_message(ErrorCode::Unexpected, "too much for one entry"))?;
    Ok(integer(value))
}

fn push_text(bytes: &mut Vec<u8>, text: Option<&str>) -> Result<(), AppError> {
    match text {
        Some(text) => {
            bytes.extend(count(text.len())?);
            bytes.extend(text.as_bytes());
        }
        None => bytes.extend(integer(-1)),
    }
    Ok(())
}

pub async fn write_start(start: &Start<'_>, output: &mut Output<'_>) -> Result<(), AppError> {
    let mut bytes = ARCHIVE_START.to_vec();
    bytes.extend(VERSION);
    bytes.extend([INTEGER_SIZE, OFFSET_SIZE, CUSTOM_FORMAT]);
    bytes.extend(integer(LEVEL as i32));
    let time = start.time;
    let parts = [
        time.second(),
        time.minute(),
        time.hour(),
        time.day(),
        time.month0(),
    ];
    for part in parts {
        bytes.extend(integer(part as i32));
    }
    bytes.extend(integer(time.year() - 1900));
    bytes.extend(integer(DAYLIGHT_SAVING_UNKNOWN));
    push_text(&mut bytes, Some(start.database))?;
    push_text(&mut bytes, Some(start.server_version))?;
    let program = concat!("Adminer Instrument ", env!("CARGO_PKG_VERSION"));
    push_text(&mut bytes, Some(program))?;
    bytes.extend(count(start.entries)?);
    output.write(&bytes).await
}

pub async fn write_item(id: u32, item: &Item, output: &mut Output<'_>) -> Result<(), AppError> {
    let mut bytes = Vec::new();
    let known = |text: &str| (!text.is_empty()).then(|| format!("{text}\n"));
    bytes.extend(count(id as usize)?);
    bytes.extend(integer(item.has_data.into()));
    push_text(&mut bytes, Some(&item.node.0.to_string()))?;
    push_text(&mut bytes, Some(&item.node.1.to_string()))?;
    push_text(&mut bytes, Some(&item.tag))?;
    push_text(&mut bytes, Some(&item.kind))?;
    bytes.extend(integer(item.section as i32));
    push_text(
        &mut bytes,
        Some(&known(&item.definition).unwrap_or_default()),
    )?;
    push_text(&mut bytes, Some(&known(&item.drop).unwrap_or_default()))?;
    push_text(&mut bytes, known(&item.copy).as_deref())?;
    push_text(&mut bytes, item.schema.as_deref())?;
    push_text(&mut bytes, None)?;
    push_text(&mut bytes, item.access_method.as_deref())?;
    push_text(&mut bytes, Some(""))?;
    push_text(&mut bytes, Some("false"))?;
    for need in &item.needs {
        push_text(&mut bytes, Some(&need.to_string()))?;
    }
    push_text(&mut bytes, None)?;
    bytes.push(if item.has_data {
        OFFSET_NOT_SET
    } else {
        OFFSET_NO_DATA
    });
    bytes.extend([0; OFFSET_SIZE as usize]);
    output.write(&bytes).await
}

pub async fn start_block(kind: u8, id: u32, output: &mut Output<'_>) -> Result<(), AppError> {
    output.write(&[kind]).await?;
    output.write(&count(id as usize)?).await
}

impl Item {
    pub fn new(kind: &str, tag: impl Into<String>, section: Section) -> Self {
        Self {
            kind: kind.to_owned(),
            tag: tag.into(),
            section,
            node: (0, 0),
            schema: None,
            access_method: None,
            definition: String::new(),
            drop: String::new(),
            copy: String::new(),
            needs: Vec::new(),
            has_data: false,
        }
    }
}

impl Packer {
    pub fn new() -> Self {
        Self {
            state: Compress::new(Level::new(LEVEL), true),
            part: Vec::with_capacity(PART_BYTES),
        }
    }

    pub async fn write(
        &mut self,
        mut bytes: &[u8],
        output: &mut Output<'_>,
    ) -> Result<(), AppError> {
        while !bytes.is_empty() {
            let before = self.state.total_in();
            self.pack(bytes, FlushCompress::None)?;
            bytes = &bytes[(self.state.total_in() - before) as usize..];
            if self.part.len() == PART_BYTES {
                self.hand_out(output).await?;
            }
        }
        Ok(())
    }

    pub async fn finish(mut self, output: &mut Output<'_>) -> Result<(), AppError> {
        loop {
            let status = self.pack(&[], FlushCompress::Finish)?;
            if !self.part.is_empty() {
                self.hand_out(output).await?;
            }
            if status == Status::StreamEnd {
                return output.write(&integer(0)).await;
            }
        }
    }

    fn pack(&mut self, bytes: &[u8], flush: FlushCompress) -> Result<Status, AppError> {
        self.state
            .compress_vec(bytes, &mut self.part, flush)
            .map_err(|error| AppError::with_message(ErrorCode::Unexpected, error.to_string()))
    }

    async fn hand_out(&mut self, output: &mut Output<'_>) -> Result<(), AppError> {
        output.write(&count(self.part.len())?).await?;
        output.write(&self.part).await?;
        self.part.clear();
        Ok(())
    }
}
