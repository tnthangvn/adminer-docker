use std::{fs, path::PathBuf};

use bytes::Bytes;
use ig_core::{AppError, ArchiveContents, ByteSource, ErrorCode};

use super::{Compression, LARGE_OBJECTS, block::Block, input::Input, read_contents, toc::Header};

const ROWS: &[u8] = b"1\tone\n2\ttwo\n\\.\n\n\n";

struct Pieces {
    bytes: Bytes,
    size: usize,
}

#[async_trait::async_trait]
impl ByteSource for Pieces {
    async fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        if self.bytes.is_empty() {
            return Ok(None);
        }
        let size = self.size.min(self.bytes.len());
        Ok(Some(self.bytes.split_to(size)))
    }
}

fn pieces(bytes: &[u8], size: usize) -> Pieces {
    Pieces {
        bytes: Bytes::copy_from_slice(bytes),
        size,
    }
}

fn archives() -> Vec<(String, Vec<u8>)> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/support/archives");
    let files = fs::read_dir(folder)
        .unwrap()
        .map(|file| file.unwrap().path());
    let mut archives: Vec<_> = files
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "dump")
        })
        .map(|path| {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            (name, fs::read(&path).unwrap())
        })
        .collect();
    archives.sort();
    assert!(!archives.is_empty());
    archives
}

fn archive(name: &str) -> Vec<u8> {
    let found = archives().into_iter().find(|(found, _)| found == name);
    found.unwrap().1
}

async fn unpack(bytes: &[u8], size: usize) -> Result<Vec<(String, Vec<u8>)>, AppError> {
    let mut source = pieces(bytes, size);
    let mut input = Input::new(&mut source);
    let mut header = Header::read(&mut input).await?;
    let mut kinds = Vec::new();
    while let Some(entry) = header.next_entry(&mut input).await? {
        let name = entry.texts[0].as_deref().unwrap_or_default();
        let label = format!("{} {}", entry.kind, String::from_utf8_lossy(name));
        kinds.push((entry.id, label, entry.kind));
    }
    let mut unpacked = Vec::new();
    while input.byte_or_end().await?.is_some() {
        let id = input.integer(header.integer_size).await?;
        let found = kinds
            .iter()
            .find(|(entry, ..)| i64::from(*entry) == i64::from(id));
        let Some((_, label, kind)) = found else {
            return Err(super::damaged("unknown entry"));
        };
        if kind != LARGE_OBJECTS {
            let data = read_block(&mut input, &header).await?;
            unpacked.push((label.clone(), data));
            continue;
        }
        loop {
            let object = input.integer(header.integer_size).await?;
            if object == 0 {
                break;
            }
            let data = read_block(&mut input, &header).await?;
            unpacked.push((object.to_string(), data));
        }
    }
    Ok(unpacked)
}

async fn read_block(input: &mut Input<'_>, header: &Header) -> Result<Vec<u8>, AppError> {
    let mut block = Block::new(input, header.integer_size, header.compression);
    let mut data = Vec::new();
    while let Some(part) = block.next().await? {
        assert!(part.len() <= 64 * 1024);
        data.extend_from_slice(&part);
    }
    Ok(data)
}

async fn contents(bytes: &[u8]) -> Result<Option<ArchiveContents>, AppError> {
    read_contents(&mut pieces(bytes, 1000)).await
}

fn integer(value: i32) -> Vec<u8> {
    let mut bytes = vec![u8::from(value < 0)];
    bytes.extend(value.unsigned_abs().to_le_bytes());
    bytes
}

fn chunk(data: &[u8]) -> Vec<u8> {
    [integer(data.len() as i32), data.to_vec()].concat()
}

fn header(minor: u8, integer_size: u8, offset_size: u8, format: u8) -> Vec<u8> {
    [
        b"PGDMP".as_slice(),
        &[1, minor, 0, integer_size, offset_size, format],
    ]
    .concat()
}

fn start_with_entries(count: i32) -> Vec<u8> {
    let mut bytes = header(16, 4, 8, 1);
    bytes.push(0);
    for part in [1, 2, 3, 4, 5, 126, 0] {
        bytes.extend(integer(part));
    }
    for text in ["shop", "17.0", "17.0"] {
        bytes.extend(chunk(text.as_bytes()));
    }
    bytes.extend(integer(count));
    bytes
}

async fn decompress(data: &[u8], compression: Compression) -> Result<Vec<u8>, AppError> {
    let framed: Vec<u8> = data.chunks(7).flat_map(chunk).chain(integer(0)).collect();
    let mut source = pieces(&framed, 11);
    let mut input = Input::new(&mut source);
    let mut block = Block::new(&mut input, 4, compression);
    let mut out = Vec::new();
    while let Some(part) = block.next().await? {
        out.extend_from_slice(&part);
    }
    assert_eq!(input.byte_or_end().await?, None);
    Ok(out)
}

fn compressed(compression: Compression) -> Vec<u8> {
    use std::io::Write;
    match compression {
        Compression::None => ROWS.to_vec(),
        Compression::Zlib => {
            let level = flate2::Compression::default();
            let mut writer = flate2::write::ZlibEncoder::new(Vec::new(), level);
            writer.write_all(ROWS).unwrap();
            writer.finish().unwrap()
        }
        Compression::Lz4 => {
            let mut writer = lz4_flex::frame::FrameEncoder::new(Vec::new());
            writer.write_all(ROWS).unwrap();
            writer.finish().unwrap()
        }
        Compression::Zstd => {
            ruzstd::encoding::compress_to_vec(ROWS, ruzstd::encoding::CompressionLevel::Fastest)
        }
    }
}

#[tokio::test]
async fn reads_every_version_and_compression() {
    for (name, bytes) in archives() {
        let whole = unpack(&bytes, usize::MAX)
            .await
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(whole.len() > 1 || name == "17-latin1", "{name}");
        assert_eq!(whole, unpack(&bytes, 1).await.unwrap(), "{name}");
    }
}

#[tokio::test]
async fn reads_the_same_rows_whatever_the_compression() {
    let plain = unpack(&archive("18-none"), 4096).await.unwrap();
    let photo = plain.iter().find(|(label, _)| label == "424242").unwrap();
    assert_eq!(photo.1, [0, 0xff, 0x5c, 0x2e, 0x0a].repeat(6000));
    assert!(plain.contains(&("424243".to_owned(), Vec::new())));
    let rows = |unpacked: &[(String, Vec<u8>)]| {
        let mut rows = unpacked.to_vec();
        rows.sort();
        rows
    };
    for name in ["18-lz4", "18-zstd", "18-statistics", "17-gzip", "16-lz4"] {
        let other = unpack(&archive(name), 4096).await.unwrap();
        assert_eq!(rows(&other), rows(&plain), "{name}");
    }
}

#[tokio::test]
async fn tells_what_is_in_an_archive() {
    let found = contents(&archive("18-zstd")).await.unwrap().unwrap();
    assert_eq!(found.database.as_deref(), Some("Cửa hàng"));
    assert!(found.server_version.unwrap().starts_with("18."));
    assert!(found.dump_version.unwrap().starts_with("18."));
    assert!(found.created.unwrap().starts_with("20"));
    assert_eq!(found.tables, 11);
    assert_eq!(found.schemas, ["Kho \"1\"", "parts", "public"]);
    assert!(found.large_objects);
    assert!(found.complete);
}

#[tokio::test]
async fn tells_what_the_start_of_an_archive_holds() {
    let bytes = archive("17-gzip");
    let found = contents(&bytes[..8000]).await.unwrap().unwrap();
    assert_eq!(found.database.as_deref(), Some("Cửa hàng"));
    assert!(!found.complete);
}

#[tokio::test]
async fn a_text_file_has_no_archive_contents() {
    assert!(
        contents(b"CREATE TABLE a (id int);")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn every_cut_is_noticed() {
    for name in ["9.6.7-gzip", "10.2-none", "17-latin1"] {
        let bytes = archive(name);
        let whole = unpack(&bytes, 4096).await.unwrap();
        for length in (0..bytes.len()).rev().step_by(3) {
            if let Ok(found) = unpack(&bytes[..length], 4096).await {
                assert!(found.len() < whole.len(), "{name} cut to {length} bytes");
            }
        }
    }
}

#[tokio::test]
async fn damaged_bytes_never_panic() {
    for name in ["9.6.7-gzip", "10.2-none", "17-latin1"] {
        let bytes = archive(name);
        for place in (0..bytes.len()).step_by(3) {
            for value in [0xff, bytes[place] ^ 0x11] {
                let mut damaged = bytes.clone();
                damaged[place] = value;
                let _ = unpack(&damaged, 4096).await;
            }
        }
    }
    for name in ["18-lz4", "18-zstd"] {
        let bytes = archive(name);
        for place in (0..bytes.len()).step_by(41) {
            let mut damaged = bytes.clone();
            damaged[place] ^= 0x55;
            let _ = unpack(&damaged, 4096).await;
        }
    }
}

#[tokio::test]
async fn other_versions_are_named() {
    for (major, minor) in [(1, 11), (1, 17), (2, 14), (0, 0)] {
        let mut bytes = header(minor, 4, 8, 1);
        bytes[5] = major;
        let error = contents(&bytes).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::ArchiveVersion);
        let message = format!("archive version {major}.{minor}");
        assert_eq!(error.message, Some(message));
    }
}

#[tokio::test]
async fn hostile_headers_are_refused() {
    let cases = [
        header(14, 0, 8, 1),
        header(14, 33, 8, 1),
        header(14, 4, 0, 1),
        header(14, 4, 255, 1),
        header(14, 4, 8, 3),
        start_with_entries(-1),
        [start_with_entries(1), integer(0)].concat(),
        [start_with_entries(1), integer(-5)].concat(),
        [
            start_with_entries(1),
            integer(1),
            integer(0),
            integer(i32::MAX),
        ]
        .concat(),
    ];
    for bytes in cases {
        let error = unpack(&bytes, 4096).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::ImportUnreadable, "{bytes:?}");
    }
}

#[tokio::test]
async fn wide_numbers_are_read() {
    let bytes = [0, 5, 0, 0, 0, 0, 0, 0, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0];
    let mut source = pieces(&bytes, 4);
    let mut input = Input::new(&mut source);
    assert_eq!(input.integer(8).await.unwrap(), 5);
    assert_eq!(input.integer(8).await.unwrap(), -2);
    let mut source = pieces(&[0, 0, 0, 0, 0, 1, 0, 0, 0], 4);
    assert!(Input::new(&mut source).integer(8).await.is_err());
}

#[tokio::test]
async fn compressed_data_must_be_whole() {
    for compression in [Compression::Zlib, Compression::Lz4, Compression::Zstd] {
        let data = compressed(compression);
        assert_eq!(decompress(&data, compression).await.unwrap(), ROWS);
        assert_eq!(decompress(&[], compression).await.unwrap(), b"");
        for length in 1..data.len() {
            let found = decompress(&data[..length], compression).await;
            let error = found.expect_err(&format!("{compression:?} cut to {length}"));
            assert_eq!(error.code, ErrorCode::ImportUnreadable);
        }
    }
}
