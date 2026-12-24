use std::{
    collections::HashSet,
    io::{self, Write},
    mem,
    sync::{Arc, Mutex, PoisonError},
};

use async_trait::async_trait;
use axum::body::Bytes;
use flate2::{Compression, write::GzEncoder};
use ig_core::{AppError, ByteSink, ErrorCode};
use tokio::sync::mpsc::Sender;
use zip::{
    CompressionMethod, ZipWriter,
    write::{SimpleFileOptions, StreamWriter},
};

const CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    Plain,
    Gzip,
    Zip,
}

pub struct Download {
    packer: Packer,
    extension: &'static str,
    names: HashSet<String>,
    packed: Packed,
    sender: Sender<Result<Bytes, AppError>>,
}

enum Packer {
    Plain,
    Gzip(GzEncoder<Packed>),
    Zip(Box<ZipWriter<StreamWriter<Packed>>>),
}

#[derive(Clone, Default)]
struct Packed(Arc<Mutex<Vec<u8>>>);

impl Packed {
    fn take(&self, at_least: usize) -> Option<Bytes> {
        let mut bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        (bytes.len() >= at_least).then(|| mem::take(&mut *bytes).into())
    }
}

impl Write for Packed {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut packed = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        packed.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Download {
    pub fn new(
        packing: Packing,
        extension: &'static str,
        sender: Sender<Result<Bytes, AppError>>,
    ) -> Self {
        let packed = Packed::default();
        Self {
            packer: match packing {
                Packing::Plain => Packer::Plain,
                Packing::Gzip => {
                    Packer::Gzip(GzEncoder::new(packed.clone(), Compression::default()))
                }
                Packing::Zip => Packer::Zip(Box::new(ZipWriter::new_stream(packed.clone()))),
            },
            extension,
            names: HashSet::new(),
            packed,
            sender,
        }
    }

    pub async fn finish(mut self) -> Result<(), AppError> {
        match mem::replace(&mut self.packer, Packer::Plain) {
            Packer::Plain => {}
            Packer::Gzip(encoder) => drop(encoder.finish().map_err(unexpected)?),
            Packer::Zip(archive) => drop(archive.finish().map_err(unexpected)?),
        }
        self.send(1).await
    }

    async fn send(&self, at_least: usize) -> Result<(), AppError> {
        if let Some(bytes) = self.packed.take(at_least) {
            let sent = self.sender.send(Ok(bytes)).await;
            sent.map_err(|_| ErrorCode::QueryCancelled)?;
        }
        Ok(())
    }

    fn file_name(&mut self, table: &str) -> String {
        let table = safe_name(table);
        let mut name = format!("{table}.{}", self.extension);
        let mut number = 2;
        while !self.names.insert(name.to_lowercase()) {
            name = format!("{table} ({number}).{}", self.extension);
            number += 1;
        }
        name
    }
}

#[async_trait]
impl ByteSink for Download {
    async fn start_file(&mut self, table: &str) -> Result<(), AppError> {
        let name = self.file_name(table);
        if let Packer::Zip(archive) = &mut self.packer {
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .large_file(true);
            archive.start_file(name, options).map_err(unexpected)?;
        }
        Ok(())
    }

    async fn write(&mut self, bytes: Bytes) -> Result<(), AppError> {
        match &mut self.packer {
            Packer::Plain => self.packed.write_all(&bytes),
            Packer::Gzip(encoder) => encoder.write_all(&bytes),
            Packer::Zip(archive) => archive.write_all(&bytes),
        }
        .map_err(unexpected)?;
        self.send(CHUNK_BYTES).await
    }
}

pub fn safe_name(name: &str) -> String {
    let is_unsafe = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
    let name = name.replace(is_unsafe, "_");
    match name.as_str() {
        "" | "." | ".." => "_".to_owned(),
        _ => name,
    }
}

fn unexpected(error: impl std::error::Error) -> AppError {
    AppError::with_message(ErrorCode::Unexpected, error.to_string())
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;

    use super::*;

    #[test]
    fn names_files_without_leaving_the_folder() {
        for (name, expected) in [
            ("đơn hàng", "đơn hàng"),
            ("../a/b", ".._a_b"),
            ("..", "_"),
            ("", "_"),
            ("C:\\x\n\"", "C__x__"),
        ] {
            assert_eq!(safe_name(name), expected, "{name:?}");
        }

        let mut download = Download::new(Packing::Zip, "csv", mpsc::channel(1).0);
        let names = ["a/b", "a_b", "A_B"].map(|name| download.file_name(name));
        assert_eq!(names, ["a_b.csv", "a_b (2).csv", "A_B (3).csv"]);
    }
}
