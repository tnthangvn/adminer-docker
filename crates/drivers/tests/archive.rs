mod support;

use std::{fs, path::PathBuf, sync::Arc};

use ig_core::{AppError, ErrorCode, ImportNoteKind, SqlDriver, SqlImport, SqlImportReport};
use support::{
    Server,
    dump::{Chunks, assert_same_dump, dump, in_container, run_in_container},
};
use tokio_postgres::Client;

const CLEAN: SqlImport = SqlImport {
    schema: String::new(),
    stop_on_error: true,
    transaction: false,
    replace: false,
};

fn archive(name: &str) -> Vec<u8> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/support/archives");
    fs::read(folder.join(format!("{name}.dump"))).unwrap()
}

async fn restore(
    driver: &Arc<dyn SqlDriver>,
    database: &str,
    content: &[u8],
    options: &SqlImport,
) -> Result<SqlImportReport, AppError> {
    let mut source = Chunks::new(content, 1000);
    driver.import_sql(database, options, &mut source).await
}

async fn restore_cleanly(
    driver: &Arc<dyn SqlDriver>,
    database: &str,
    content: &[u8],
    options: &SqlImport,
) -> SqlImportReport {
    let report = restore(driver, database, content, options).await.unwrap();
    assert_eq!(report.errors.first(), None);
    assert_eq!(report.failed, 0);
    report
}

async fn pg_restore(database: &str, content: &[u8]) -> bool {
    let options = ["--no-owner", "--no-acl", "--dbname", database];
    let output = run_in_container(&[&["pg_restore"], &options[..]].concat(), content).await;
    let errors = String::from_utf8_lossy(&output.stderr);
    if errors.contains("unsupported version") {
        return false;
    }
    let has_only_public = errors.contains("errors ignored on restore: 1\n")
        && errors.contains("schema \"public\" already exists");
    assert!(output.status.success() || has_only_public, "{errors}");
    true
}

async fn text(client: &Client, sql: &str) -> String {
    client.query_one(sql, &[]).await.unwrap().get(0)
}

async fn count(client: &Client, sql: &str) -> i64 {
    client.query_one(sql, &[]).await.unwrap().get(0)
}

#[tokio::test]
async fn restores_like_pg_restore() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let [ours, theirs] = ["ig_archive_ours", "ig_archive_theirs"];
    let mut expected = String::new();
    let mut is_known = true;
    for name in [
        "9.6.7-gzip",
        "10.2-none",
        "11-gzip",
        "12-gzip",
        "12-none",
        "14-gzip",
        "14-inserts",
        "16-gzip",
        "16-lz4",
        "16-zstd",
        "17-gzip",
        "17-latin1",
        "17-lz4",
        "17-zstd",
        "18-lz4",
        "18-none",
        "18-statistics",
        "18-zstd",
    ] {
        println!("{name}");
        let content = archive(name);
        if name != "18-statistics" {
            server.create_database(theirs).await;
            is_known = pg_restore(theirs, &content).await;
            expected = dump(theirs).await;
        }
        assert_eq!(expected.contains("CREATE TABLE"), is_known);
        for transaction in [false, true] {
            let client = server.create_database(ours).await;
            let driver = server.driver(ours).await;
            let options = SqlImport {
                transaction,
                ..CLEAN
            };
            let report = restore_cleanly(&driver, ours, &content, &options).await;
            if is_known {
                assert_same_dump(&dump(ours).await, &expected);
            }
            let contents = report.archive.unwrap().contents;
            assert_eq!(contents.database.as_deref(), Some("Cửa hàng"));
            if expected.contains("MATERIALIZED VIEW") {
                let filled = "SELECT n FROM parts.counted";
                assert_eq!(count(&client, filled).await, 3);
            }
        }
    }
    server.drop_database(ours).await;
    server.drop_database(theirs).await;
}

#[tokio::test]
async fn tells_what_was_left_out() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_archive_notes";
    let client = server.create_database(name).await;
    client
        .batch_execute("CREATE SCHEMA parts; CREATE EXTENSION citext WITH SCHEMA parts")
        .await
        .unwrap();
    let driver = server.driver(name).await;
    let options = SqlImport {
        transaction: true,
        ..CLEAN
    };
    let report = restore_cleanly(&driver, name, &archive("18-statistics"), &options).await;
    let notes = report.archive.unwrap().notes;
    let kinds: Vec<_> = notes.iter().map(|note| note.kind).collect();
    let expected = [
        ImportNoteKind::Privileges,
        ImportNoteKind::Statistics,
        ImportNoteKind::ExtensionKept,
    ];
    assert_eq!(kinds, expected, "{notes:?}");
    let kept = notes
        .iter()
        .find(|n| n.kind == ImportNoteKind::ExtensionKept);
    assert_eq!(kept.unwrap().object.as_deref(), Some("citext"));
    server.drop_database(name).await;
}

#[tokio::test]
async fn a_missing_extension_does_not_stop_it() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_archive_extension";
    server.create_database(name).await;
    let driver = server.driver(name).await;
    let source = "ig_archive_extension_source";
    let from = server.create_database(source).await;
    from.batch_execute("CREATE EXTENSION hstore; CREATE TABLE kept (id int)")
        .await
        .unwrap();
    let made = run_in_container(&["pg_dump", "--format=custom", "-Z0", source], b"").await;
    let content = replace_bytes(
        &made.stdout,
        b"CREATE EXTENSION IF NOT EXISTS hstore",
        b"CREATE EXTENSION IF NOT EXISTS hstorx",
    );
    for transaction in [false, true] {
        let client = server.create_database(name).await;
        let options = SqlImport {
            transaction,
            ..CLEAN
        };
        let report = restore_cleanly(&driver, name, &content, &options).await;
        let notes = report.archive.unwrap().notes;
        assert_eq!(notes[0].kind, ImportNoteKind::NotRestored);
        assert_eq!(notes[0].object.as_deref(), Some("EXTENSION hstore"));
        assert!(notes[0].message.as_ref().unwrap().contains("hstorx"));
        assert_eq!(count(&client, "SELECT count(*) FROM kept").await, 0);
    }
    server.drop_database(name).await;
    server.drop_database(source).await;
}

fn replace_bytes(content: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let place = content.windows(from.len()).position(|part| part == from);
    let mut content = content.to_vec();
    content[place.unwrap()..][..to.len()].copy_from_slice(to);
    content
}

#[tokio::test]
async fn existing_objects_are_kept_or_replaced() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_archive_replace";
    let content = archive("16-gzip");
    let client = server.create_database(name).await;
    let driver = server.driver(name).await;
    restore_cleanly(&driver, name, &content, &CLEAN).await;
    let expected = dump(name).await;
    client
        .batch_execute(
            "CREATE TABLE parts.mine (id int);
            ALTER TABLE parts.big ADD more int;
            DELETE FROM public.customer WHERE id = 2;
            INSERT INTO parts.quick VALUES (9, 'mine');
            SELECT lo_put(424242, 0, '\\x99')",
        )
        .await
        .unwrap();
    let changed = dump(name).await;

    let stopped = restore(&driver, name, &content, &CLEAN).await.unwrap();
    assert_eq!(stopped.failed, 1);
    assert!(stopped.errors[0].object.is_some());
    assert_same_dump(&dump(name).await, &changed);

    let going_on = SqlImport {
        stop_on_error: false,
        ..CLEAN
    };
    let report = restore(&driver, name, &content, &going_on).await.unwrap();
    assert!(report.failed > 20);
    let tables = report.errors.iter().filter_map(|e| e.object.as_deref());
    let tables: Vec<_> = tables.filter(|o| o.starts_with("TABLE ")).collect();
    assert!(tables.contains(&"TABLE parts.quick"), "{tables:?}");
    assert!(tables.contains(&"TABLE DATA parts.quick"), "{tables:?}");
    assert_same_dump(&dump(name).await, &changed);

    for transaction in [false, true] {
        let options = SqlImport {
            replace: true,
            transaction,
            ..CLEAN
        };
        restore_cleanly(&driver, name, &content, &options).await;
        assert_eq!(count(&client, "SELECT count(*) FROM parts.mine").await, 0);
        client.batch_execute("DROP TABLE parts.mine").await.unwrap();
        assert_same_dump(&dump(name).await, &expected);
        client
            .batch_execute("CREATE TABLE parts.mine (id int)")
            .await
            .unwrap();
    }

    client
        .batch_execute("CREATE VIEW parts.on_quick AS SELECT id FROM parts.quick")
        .await
        .unwrap();
    let before = dump(name).await;
    let options = SqlImport {
        replace: true,
        transaction: true,
        ..CLEAN
    };
    let report = restore(&driver, name, &content, &options).await.unwrap();
    assert_eq!(report.failed, 1);
    let error = &report.errors[0];
    assert_eq!(error.object.as_deref(), Some("DROP TABLE parts.quick"));
    assert!(
        error.message.contains("parts.on_quick"),
        "{}",
        error.message
    );
    assert_same_dump(&dump(name).await, &before);

    let empty = "ig_archive_replace_empty";
    server.create_database(empty).await;
    let options = SqlImport {
        replace: true,
        transaction: false,
        ..CLEAN
    };
    restore_cleanly(&driver, empty, &content, &options).await;
    assert_same_dump(&dump(empty).await, &expected);
    server.drop_database(name).await;
    server.drop_database(empty).await;
}

#[tokio::test]
async fn a_cut_off_archive_is_told() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_archive_cut";
    let content = archive("12-none");
    for transaction in [false, true] {
        for length in [content.len() - 1, content.len() - 20_000, 60_000, 3000] {
            let client = server.create_database(name).await;
            let driver = server.driver(name).await;
            let options = SqlImport {
                transaction,
                ..CLEAN
            };
            let error = restore(&driver, name, &content[..length], &options).await;
            let error = error.unwrap_err();
            assert_eq!(error.code, ErrorCode::ImportUnreadable);
            if transaction || length == 3000 {
                let tables = "SELECT count(*) FROM pg_tables WHERE schemaname = 'parts'";
                assert_eq!(count(&client, tables).await, 0);
            } else {
                assert!(error.progress.is_some());
            }
        }
    }
    let mut longer = content.clone();
    longer.push(7);
    server.create_database(name).await;
    let driver = server.driver(name).await;
    let error = restore(&driver, name, &longer, &CLEAN).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::ArchiveOrder);
    server.drop_database(name).await;
}

#[tokio::test]
async fn one_table_can_be_restored() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let [source, name] = ["ig_archive_part_source", "ig_archive_part"];
    let from = server.create_database(source).await;
    from.batch_execute(
        "CREATE TABLE a (id int PRIMARY KEY); CREATE TABLE b (a int REFERENCES a);
        INSERT INTO a VALUES (1); INSERT INTO b VALUES (1);
        CREATE PUBLICATION all_tables FOR ALL TABLES;
        CREATE SUBSCRIPTION waiting CONNECTION 'host=localhost' PUBLICATION p
            WITH (connect = false)",
    )
    .await
    .unwrap();
    let make = ["pg_dump", "--format=custom"];
    let options: [&[&str]; 3] = [&["--table=b"], &["--data-only"], &["--schema-only"]];
    let mut archives = Vec::new();
    for options in options {
        let made = run_in_container(&[&make, options, &[source]].concat(), b"").await;
        assert!(made.status.success());
        archives.push(made.stdout);
    }
    let [table, data, schema] = <[_; 3]>::try_from(archives).unwrap();
    let client = server.create_database(name).await;
    let driver = server.driver(name).await;
    let going_on = SqlImport {
        stop_on_error: false,
        ..CLEAN
    };
    let report = restore(&driver, name, &table, &going_on).await.unwrap();
    assert_eq!(report.failed, 1);
    assert_eq!(
        report.errors[0].object.as_deref(),
        Some("FK CONSTRAINT public.b b_a_fkey")
    );
    assert_eq!(count(&client, "SELECT count(*) FROM b").await, 1);

    let client = server.create_database(name).await;
    let in_transaction = SqlImport {
        transaction: true,
        ..CLEAN
    };
    let report = restore_cleanly(&driver, name, &schema, &in_transaction).await;
    let notes = report.archive.unwrap().notes;
    assert_eq!(notes[0].kind, ImportNoteKind::AfterTransaction);
    assert_eq!(notes[0].object.as_deref(), Some("SUBSCRIPTION waiting"));
    assert_eq!(count(&client, "SELECT count(*) FROM a").await, 0);
    restore_cleanly(&driver, name, &data, &CLEAN).await;
    assert_eq!(count(&client, "SELECT count(*) FROM b").await, 1);

    let replace = SqlImport {
        replace: true,
        ..in_transaction
    };
    let report = restore(&driver, name, &schema, &replace).await.unwrap();
    assert_eq!(report.failed, 1);
    let object = report.errors[0].object.as_deref();
    assert_eq!(object, Some("DROP SUBSCRIPTION waiting"));
    assert_eq!(count(&client, "SELECT count(*) FROM b").await, 0);
    for database in [source, name] {
        let detach = "ALTER SUBSCRIPTION waiting DISABLE;
            ALTER SUBSCRIPTION waiting SET (slot_name = NONE);
            DROP SUBSCRIPTION waiting";
        in_container(
            &["psql", "--quiet", "--dbname", database, "--command", detach],
            "",
        )
        .await;
        server.drop_database(database).await;
    }
}

#[tokio::test]
async fn other_files_are_told_apart() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_archive_other";
    let client = server.create_database(name).await;
    client
        .batch_execute("CREATE TABLE a (id int)")
        .await
        .unwrap();
    let driver = server.driver(name).await;
    let tar = run_in_container(&["pg_dump", "--format=tar", name], b"").await;
    let error = restore(&driver, name, &tar.stdout, &CLEAN)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::TarArchive);
    let plain = SqlImport {
        schema: "public".to_owned(),
        ..CLEAN
    };
    let report = restore_cleanly(&driver, name, b"INSERT INTO a VALUES (1)", &plain).await;
    assert!(report.archive.is_none());
    assert_eq!(
        text(&client, "SELECT string_agg(id::text, '') FROM a").await,
        "1"
    );
    server.drop_database(name).await;
}
