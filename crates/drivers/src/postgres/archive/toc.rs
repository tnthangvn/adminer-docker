use std::collections::BTreeSet;

use ig_core::{AppError, ArchiveContents, ByteSource, ErrorCode};

use super::{Compression, LARGE_OBJECTS, RawEntry, TEXTS, damaged, input::Input};
use crate::transfer::{ARCHIVE_START, FileKind, Recognised};

const CUSTOM_FORMAT: u8 = 1;
const OLDEST: u8 = 12;
const NEWEST: u8 = 16;
const WITH_ACCESS_METHODS: u8 = 14;
const WITH_ALGORITHM: u8 = 15;
const WITH_RELATION_KINDS: u8 = 16;
const MAX_INTEGER_BYTES: u8 = 32;
const MAX_CONTENTS_BYTES: usize = 256 * 1024 * 1024;
const ENTRY_BYTES: usize = 200;
const OFFSET_NOT_SET: u8 = 1;
const OFFSET_SET: u8 = 2;
const OFFSET_NO_DATA: u8 = 3;

pub struct Header {
    minor: u8,
    pub integer_size: u8,
    offset_size: u8,
    pub compression: Compression,
    created: Option<String>,
    database: Option<String>,
    server_version: Option<String>,
    dump_version: Option<String>,
    left: i32,
    budget: usize,
}

#[derive(Default)]
pub struct Summary {
    tables: u64,
    filled_tables: u64,
    has_large_objects: bool,
    schemas: BTreeSet<String>,
}

pub async fn read_contents(
    source: &mut dyn ByteSource,
) -> Result<Option<ArchiveContents>, AppError> {
    let mut file = Recognised::read(source).await?;
    if file.kind != FileKind::Archive {
        return Ok(None);
    }
    let mut input = Input::new(&mut file);
    let mut header = Header::read(&mut input).await?;
    let mut summary = Summary::default();
    loop {
        match header.next_entry(&mut input).await {
            Ok(Some(entry)) => summary.add(&entry),
            Ok(None) => return Ok(Some(summary.finish(header, true))),
            Err(_) if input.is_cut_off => return Ok(Some(summary.finish(header, false))),
            Err(error) => return Err(error),
        }
    }
}

impl Header {
    pub async fn read(input: &mut Input<'_>) -> Result<Self, AppError> {
        if input.bytes(ARCHIVE_START.len()).await? != ARCHIVE_START {
            return Err(damaged("the file does not start like a dump"));
        }
        let major = input.byte().await?;
        let minor = input.byte().await?;
        input.skip(1).await?;
        if major != 1 || !(OLDEST..=NEWEST).contains(&minor) {
            let message = format!("archive version {major}.{minor}");
            return Err(AppError::with_message(ErrorCode::ArchiveVersion, message));
        }
        let integer_size = input.byte().await?;
        let offset_size = input.byte().await?;
        if !(1..=MAX_INTEGER_BYTES).contains(&integer_size)
            || !(1..=MAX_INTEGER_BYTES).contains(&offset_size)
        {
            return Err(damaged("the size of numbers is out of range"));
        }
        if input.byte().await? != CUSTOM_FORMAT {
            return Err(damaged("the dump is not in the custom format"));
        }
        let compression = if minor >= WITH_ALGORITHM {
            match input.byte().await? {
                0 => Compression::None,
                1 => Compression::Zlib,
                2 => Compression::Lz4,
                3 => Compression::Zstd,
                other => {
                    let message = format!("compression method {other}");
                    return Err(AppError::with_message(ErrorCode::ArchiveVersion, message));
                }
            }
        } else if input.integer(integer_size).await? == 0 {
            Compression::None
        } else {
            Compression::Zlib
        };
        let mut time = [0; 7];
        for part in &mut time {
            *part = input.integer(integer_size).await?;
        }
        let mut header = Self {
            minor,
            integer_size,
            offset_size,
            compression,
            created: written_time(time),
            database: None,
            server_version: None,
            dump_version: None,
            left: 0,
            budget: MAX_CONTENTS_BYTES,
        };
        for index in 0..3 {
            let text = header.text(input).await?;
            let text = text.map(|text| String::from_utf8_lossy(&text).into_owned());
            *[
                &mut header.database,
                &mut header.server_version,
                &mut header.dump_version,
            ][index] = text;
        }
        header.left = input.integer(integer_size).await?;
        if header.left < 0 {
            return Err(damaged("the number of entries is out of range"));
        }
        Ok(header)
    }

    pub async fn next_entry(
        &mut self,
        input: &mut Input<'_>,
    ) -> Result<Option<RawEntry>, AppError> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        self.spend(ENTRY_BYTES)?;
        let id = self.identifier(input).await?;
        let has_rows = input.integer(self.integer_size).await? != 0;
        self.number(input).await?;
        let oid = self.number(input).await?;
        let tag = self.text(input).await?;
        let kind = self.text(input).await?.unwrap_or_default();
        let kind = String::from_utf8(kind).map_err(|_| damaged("a kind of entry is unreadable"))?;
        input.integer(self.integer_size).await?;
        let definition = self.text(input).await?;
        let drop = self.text(input).await?;
        let copy = self.text(input).await?;
        let schema = self.text(input).await?;
        self.text(input).await?;
        let access_method = if self.minor >= WITH_ACCESS_METHODS {
            self.text(input).await?
        } else {
            None
        };
        if self.minor >= WITH_RELATION_KINDS {
            input.integer(self.integer_size).await?;
        }
        self.text(input).await?;
        self.text(input).await?;
        let mut dependencies = Vec::new();
        while let Some(text) = self.text(input).await? {
            self.spend(size_of::<u32>())?;
            dependencies.push(parse_number(&text)?);
        }
        let offset = input.byte().await?;
        if !matches!(offset, OFFSET_NOT_SET | OFFSET_SET | OFFSET_NO_DATA) {
            return Err(damaged("the place of the data is unreadable"));
        }
        input.skip(self.offset_size.into()).await?;
        let texts: [_; TEXTS] = [tag, definition, drop, copy, schema, access_method];
        Ok(Some(RawEntry {
            id,
            has_data: has_rows && offset != OFFSET_NO_DATA,
            oid,
            kind,
            texts,
            dependencies,
        }))
    }

    async fn identifier(&self, input: &mut Input<'_>) -> Result<u32, AppError> {
        let id = input.integer(self.integer_size).await?;
        match u32::try_from(id) {
            Ok(id) if id > 0 => Ok(id),
            _ => Err(damaged("the number of an entry is out of range")),
        }
    }

    async fn number(&mut self, input: &mut Input<'_>) -> Result<u32, AppError> {
        parse_number(&self.text(input).await?.unwrap_or_default())
    }

    async fn text(&mut self, input: &mut Input<'_>) -> Result<Option<Vec<u8>>, AppError> {
        let length = input.integer(self.integer_size).await?;
        let Ok(length) = usize::try_from(length) else {
            return Ok(None);
        };
        self.spend(length)?;
        let text = input.bytes(length).await?;
        if text.contains(&0) {
            return Err(damaged("a text in the table of contents is unreadable"));
        }
        Ok(Some(text))
    }

    fn spend(&mut self, bytes: usize) -> Result<(), AppError> {
        match self.budget.checked_sub(bytes) {
            Some(left) => self.budget = left,
            None => return Err(damaged("the table of contents is larger than 256 MB")),
        }
        Ok(())
    }
}

impl Summary {
    pub fn add(&mut self, entry: &RawEntry) {
        let [tag, .., schema, _] = &entry.texts;
        match entry.kind.as_str() {
            "TABLE" => self.tables += 1,
            "TABLE DATA" => self.filled_tables += 1,
            "BLOB" | "BLOB METADATA" | LARGE_OBJECTS => self.has_large_objects = true,
            _ => {}
        }
        let name = if entry.kind == "SCHEMA" { tag } else { schema };
        if let Some(name) = name
            && !name.is_empty()
        {
            let name = String::from_utf8_lossy(name);
            if !self.schemas.contains(&*name) {
                self.schemas.insert(name.into_owned());
            }
        }
    }

    pub fn finish(self, header: Header, is_complete: bool) -> ArchiveContents {
        ArchiveContents {
            database: header.database,
            server_version: header.server_version,
            dump_version: header.dump_version,
            created: header.created,
            tables: self.tables.max(self.filled_tables),
            schemas: self.schemas.into_iter().collect(),
            large_objects: self.has_large_objects,
            complete: is_complete,
        }
    }
}

fn parse_number(text: &[u8]) -> Result<u32, AppError> {
    let number = str::from_utf8(text).ok().and_then(|text| text.parse().ok());
    number.ok_or_else(|| damaged("a number in the table of contents is unreadable"))
}

fn written_time([second, minute, hour, day, month, year, _]: [i32; 7]) -> Option<String> {
    let is_possible = (0..=60).contains(&second)
        && (0..60).contains(&minute)
        && (0..24).contains(&hour)
        && (1..=31).contains(&day)
        && (0..12).contains(&month)
        && (0..=8099).contains(&year);
    is_possible.then(|| {
        format!(
            "{:04}-{:02}-{day:02}T{hour:02}:{minute:02}:{second:02}",
            year + 1900,
            month + 1
        )
    })
}
