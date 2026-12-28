use std::{fs, path::PathBuf};

use bytes::Bytes;
use ig_core::{AppError, ArchiveContents, ByteSink, ByteSource, ErrorCode};

use super::{
    Compression, LARGE_OBJECTS,
    block::Block,
    input::Input,
    read_contents,
    toc::Header,
    write::{Item, Packer, Section, Start, start_block, write_item, write_start},
};
use crate::transfer::Output;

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

#[derive(Default)]
struct Written(Vec<u8>);

#[async_trait::async_trait]
impl ByteSink for Written {
    async fn start_file(&mut self, _: &str) -> Result<(), AppError> {
        Ok(())
    }

    async fn write(&mut self, bytes: Bytes) -> Result<(), AppError> {
        self.0.extend_from_slice(&bytes);
        Ok(())
    }
}

#[tokio::test]
async fn reads_back_what_was_written() {
    let mut noise: u32 = 1;
    let big: Vec<u8> = (0..700_000)
        .map(|_| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (noise >> 24) as u8
        })
        .collect();
    let mut written = Written::default();
    let mut output = Output::new(&mut written);
    let start = Start {
        time: "2026-12-31T23:59:58".parse().unwrap(),
        database: "Cửa \"hàng\"",
        server_version: "17.2",
        entries: 3,
    };
    write_start(&start, &mut output).await.unwrap();
    let item = |kind: &str, tag: &str, needs: &[u32]| Item {
        schema: Some("b\"é".to_owned()),
        needs: needs.to_vec(),
        ..Item::new(kind, tag, Section::PreData)
    };
    let table = Item {
        node: (1259, 4_000_000_000),
        access_method: Some("other".to_owned()),
        definition: "CREATE TABLE a ();".to_owned(),
        drop: "DROP TABLE a;".to_owned(),
        ..item("TABLE", "a", &[])
    };
    write_item(1, &table, &mut output).await.unwrap();
    for (id, tag) in [(2, "a"), (3, "nothing")] {
        let rows = Item {
            copy: "COPY a FROM stdin;".to_owned(),
            has_data: true,
            ..item("TABLE DATA", tag, &[1])
        };
        write_item(id, &rows, &mut output).await.unwrap();
    }
    for (id, data) in [(2, big.as_slice()), (3, &[])] {
        start_block(1, id, &mut output).await.unwrap();
        let mut packer = Packer::new();
        for part in data.chunks(100_001) {
            packer.write(part, &mut output).await.unwrap();
        }
        packer.finish(&mut output).await.unwrap();
    }
    output.flush().await.unwrap();

    let found = contents(&written.0).await.unwrap().unwrap();
    assert_eq!(found.database.as_deref(), Some("Cửa \"hàng\""));
    assert_eq!(found.created.as_deref(), Some("2026-12-31T23:59:58"));
    assert_eq!(found.schemas, ["b\"é"]);
    assert_eq!((found.tables, found.complete), (2, true));
    let unpacked = unpack(&written.0, 999).await.unwrap();
    assert_eq!(unpacked.len(), 2);
    assert_eq!(unpacked[0], ("TABLE DATA a".to_owned(), big));
    assert_eq!(unpacked[1].1, b"");

    let mut source = pieces(&written.0, 100);
    let mut input = Input::new(&mut source);
    let mut header = Header::read(&mut input).await.unwrap();
    let entry = header.next_entry(&mut input).await.unwrap().unwrap();
    let entry = entry.decode().unwrap();
    assert_eq!(
        (entry.id, entry.oid, entry.has_data),
        (1, 4_000_000_000, false)
    );
    assert_eq!(entry.definition, "CREATE TABLE a ();\n");
    assert_eq!(entry.drop, "DROP TABLE a;\n");
    assert_eq!(entry.access_method, "other");
    let entry = header.next_entry(&mut input).await.unwrap().unwrap();
    let entry = entry.decode().unwrap();
    assert_eq!((entry.has_data, entry.dependencies), (true, vec![1]));
    assert_eq!(entry.copy, "COPY a FROM stdin;\n");
}
