mod block;
mod catalog;
mod dump;
mod input;
mod restore;
#[cfg(test)]
mod tests;
mod toc;
mod write;

pub use dump::{left_out, write};
pub use restore::restore;
pub use toc::read_contents;

use ig_core::{AppError, ErrorCode};

const LARGE_OBJECTS: &str = "BLOBS";
const TEXTS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Compression {
    None,
    Zlib,
    Lz4,
    Zstd,
}

struct RawEntry {
    id: u32,
    has_data: bool,
    oid: u32,
    kind: String,
    texts: [Option<Vec<u8>>; TEXTS],
    dependencies: Vec<u32>,
}

struct Entry {
    id: u32,
    has_data: bool,
    oid: u32,
    kind: String,
    tag: String,
    definition: String,
    drop: String,
    copy: String,
    schema: String,
    access_method: String,
    dependencies: Vec<u32>,
}

impl RawEntry {
    fn decode(self) -> Result<Entry, AppError> {
        let id = self.id;
        let mut texts = self.texts.into_iter().map(|text| {
            String::from_utf8(text.unwrap_or_default())
                .map_err(|_| damaged(format!("entry {id} is not in the encoding of the dump")))
        });
        let mut next = || texts.next().unwrap_or_else(|| Ok(String::new()));
        Ok(Entry {
            id,
            has_data: self.has_data,
            oid: self.oid,
            kind: self.kind,
            tag: next()?,
            definition: next()?,
            drop: next()?,
            copy: next()?,
            schema: next()?,
            access_method: next()?,
            dependencies: self.dependencies,
        })
    }
}

impl Entry {
    fn label(&self) -> String {
        if self.schema.is_empty() || self.kind == "SCHEMA" {
            format!("{} {}", self.kind, self.tag)
        } else {
            format!("{} {}.{}", self.kind, self.schema, self.tag)
        }
    }
}

fn damaged(message: impl Into<String>) -> AppError {
    AppError::with_message(ErrorCode::ImportUnreadable, message)
}
