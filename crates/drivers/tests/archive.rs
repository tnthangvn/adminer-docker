mod support;

use std::{fs, path::PathBuf, sync::Arc};

use ig_core::{
    AppError, ErrorCode, ExportFormat, ExportRequest, ExportScope, ExportedTable, ImportNoteKind,
    SqlDriver, SqlImport, SqlImportReport,
};
use support::{
    Server,
    dump::{Chunks, Files, assert_same_dump, dump, dump_with, in_container, run_in_container},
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

const SOURCE: &str = include_str!("support/archives/source.sql");
const SHOP: &str = include_str!("support/shop.sql");
const WAREHOUSE: &str = include_str!("support/warehouse.sql");
const FACTORY: &str = include_str!("support/factory.sql");
const WHOLE_SQL: &str = include_str!("support/whole.sql");

fn whole_database() -> ExportScope {
    ExportScope {
        schema: "public".to_owned(),
        whole_database: true,
        everything: false,
        tables: Vec::new(),
    }
}

async fn export(driver: &Arc<dyn SqlDriver>, database: &str, scope: ExportScope) -> Vec<u8> {
    let request = ExportRequest {
        scope,
        format: ExportFormat::Dump,
        gzip: false,
        drop_existing: false,
        filters: Vec::new(),
    };
    let mut files = Files::default();
    driver.export(database, &request, &mut files).await.unwrap();
    assert_eq!(files.0.len(), 1);
    files.0.remove(0).1
}

async fn dump_without_owners(database: &str) -> String {
    let dump = dump_with(&["--no-owner", "--no-acl"], database).await;
    let lines = dump.lines().filter(|line| !line.starts_with("-- Name: "));
    lines.collect::<Vec<_>>().join("\n")
}

async fn copy_old_pg_restore() -> &'static str {
    let script = r#"set -e
        id="$(docker create postgres:12-alpine)"
        trap 'docker rm --force --volumes "$id" > /dev/null' EXIT
        folder="$(mktemp --directory)"
        docker cp --quiet --follow-link "$id:/usr/local/bin/pg_restore" "$folder/pg_restore"
        docker cp --quiet --follow-link "$id:/usr/local/lib/libpq.so.5" "$folder/libpq.so.5"
        docker exec "$TEST_POSTGRES_CONTAINER" rm -rf /tmp/pg12
        docker cp --quiet "$folder" "$TEST_POSTGRES_CONTAINER:/tmp/pg12"
        docker exec "$TEST_POSTGRES_CONTAINER" chmod -R a+rX /tmp/pg12
        rm -r "$folder""#;
    let output = tokio::process::Command::new("bash")
        .args(["-c", script])
        .output()
        .await
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    "LD_LIBRARY_PATH=/tmp/pg12 /tmp/pg12/pg_restore"
}

async fn restore_by(program: &str, options: &str, content: &[u8]) -> String {
    let command = format!("{program} {options} --exit-on-error");
    let output = run_in_container(&["sh", "-c", &command], content).await;
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && errors.is_empty(),
        "{command}: {errors}"
    );
    String::from_utf8(output.stdout).unwrap()
}

#[tokio::test]
async fn exports_what_pg_restore_restores() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let [source, copy] = ["ig_dump_from", "ig_dump_to"];
    let old = copy_old_pg_restore().await;
    let version = restore_by(old, "--version", b"").await;
    assert!(version.contains(" 12."), "{version}");
    for (name, script) in [
        ("source", SOURCE),
        ("whole", WHOLE_SQL),
        ("shop", SHOP),
        ("warehouse", WAREHOUSE),
        ("factory", FACTORY),
    ] {
        println!("{name}");
        let client = server.create_database(source).await;
        client.batch_execute(script).await.unwrap();
        let driver = server.driver(source).await;
        let expected = dump_without_owners(source).await;
        let content = export(&driver, source, whole_database()).await;
        let into = format!("--no-owner --dbname {copy}");
        for program in ["pg_restore", old] {
            println!("{program}");
            let list = restore_by(program, "--list", &content).await;
            assert!(list.contains("TOC Entries: "), "{list}");
            server.create_database(copy).await;
            restore_by(program, &into, &content).await;
            assert_same_dump(&dump_without_owners(copy).await, &expected);
            server.create_database(copy).await;
            let program = format!("cat > /tmp/ours.dump; {program}");
            let several = format!("{into} --jobs 3 /tmp/ours.dump");
            restore_by(&program, &several, &content).await;
            assert_same_dump(&dump_without_owners(copy).await, &expected);
            let replace = format!("{into} --clean --if-exists /tmp/ours.dump");
            restore_by(&program, &replace, &content).await;
            assert_same_dump(&dump_without_owners(copy).await, &expected);
        }
        for transaction in [false, true] {
            server.create_database(copy).await;
            let driver = server.driver(copy).await;
            for replace in [false, true] {
                let options = SqlImport {
                    transaction,
                    replace,
                    ..CLEAN
                };
                restore_cleanly(&driver, copy, &content, &options).await;
                assert_same_dump(&dump_without_owners(copy).await, &expected);
            }
        }
    }
    server.drop_database(source).await;
    server.drop_database(copy).await;
}

#[tokio::test]
async fn exports_a_schema_and_tells_what_is_missing() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let [source, copy] = ["ig_dump_schema", "ig_dump_schema_copy"];
    let client = server.create_database(source).await;
    client.batch_execute(SOURCE).await.unwrap();
    client
        .batch_execute(
            r#"CREATE PUBLICATION "tin tức" FOR TABLE parts.big;
            CREATE OPERATOR parts.=== (FUNCTION = texteq, LEFTARG = text, RIGHTARG = text);
            CREATE CAST (parts.address AS parts.state) WITH INOUT;
            CREATE FOREIGN DATA WRAPPER far;
            CREATE SERVER away FOREIGN DATA WRAPPER far;
            CREATE USER MAPPING FOR postgres SERVER away;
            CREATE FOREIGN TABLE parts.remote (id int) SERVER away;
            CREATE TRUSTED LANGUAGE pltoo HANDLER plpgsql_call_handler;
            ALTER DATABASE ig_dump_schema SET work_mem = '5MB';
            COMMENT ON DATABASE ig_dump_schema IS 'x'"#,
        )
        .await
        .unwrap();
    let driver = server.driver(source).await;
    let told = driver.left_out(source, &whole_database()).await.unwrap();
    assert_eq!(told.large_objects, 0);
    assert_eq!(
        told.objects,
        [
            "cast (parts.address AS parts.state)",
            "comment on database ig_dump_schema",
            "foreign-data wrapper far",
            "language pltoo",
            "operator parts.===(pg_catalog.text,pg_catalog.text)",
            "publication \"tin tức\"",
            "rows of foreign table parts.remote",
            "settings of database ig_dump_schema",
            "user mapping for postgres on server away",
        ]
    );

    let parts = ExportScope {
        schema: "parts".to_owned(),
        everything: true,
        whole_database: false,
        tables: Vec::new(),
    };
    let told = driver.left_out(source, &parts).await.unwrap();
    assert_eq!(told.large_objects, 2);
    let publication = "publication \"tin tức\" of table parts.big".to_owned();
    assert!(told.objects.contains(&publication), "{told:?}");
    client
        .batch_execute(
            "DROP FOREIGN TABLE parts.remote; DROP CAST (parts.address AS parts.state);
            DROP OPERATOR parts.=== (text, text); DROP VIEW parts.a_last, parts.z_first, parts.grouped CASCADE",
        )
        .await
        .unwrap();
    let content = export(&driver, source, parts).await;
    let only = ["--no-owner", "--no-acl", "--schema=parts"];
    let expected = dump_with(&only, source).await;
    server.create_database(copy).await;
    let into = format!("--no-owner --dbname {copy}");
    restore_by("pg_restore", &into, &content).await;
    let actual = dump_with(&only, copy).await;
    assert_same_dump(&actual, &expected);
    server.drop_database(copy).await;
    server.drop_database(source).await;
}

#[tokio::test]
async fn exports_chosen_tables() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let [source, copy] = ["ig_dump_tables", "ig_dump_tables_copy"];
    let client = server.create_database(source).await;
    client.batch_execute(SOURCE).await.unwrap();
    let driver = server.driver(source).await;
    let table = |name: &str, structure, data| ExportedTable {
        name: name.to_owned(),
        structure,
        data,
    };
    let scope = ExportScope {
        schema: "parts".to_owned(),
        whole_database: false,
        everything: false,
        tables: vec![
            table("sale", true, true),
            table("quick", true, false),
            table("big", false, true),
        ],
    };
    let told = driver.left_out(source, &scope).await.unwrap();
    assert_eq!(told.objects, Vec::<String>::new());
    let content = export(&driver, source, scope).await;
    let to = server.create_database(copy).await;
    to.batch_execute("CREATE SCHEMA parts; CREATE TABLE parts.big (id int, body text)")
        .await
        .unwrap();
    let driver = server.driver(copy).await;
    let report = restore_cleanly(&driver, copy, &content, &CLEAN).await;
    let contents = report.archive.unwrap().contents;
    assert_eq!(contents.tables, 5);
    let created: chrono::NaiveDateTime = contents.created.unwrap().parse().unwrap();
    let age = chrono::Local::now().naive_local() - created;
    assert!((0..60).contains(&age.num_seconds()), "{created}");
    for (table, rows) in [("sale", 2), ("quick", 0), ("big", 300)] {
        let rows_in = format!("SELECT count(*) FROM parts.{table}");
        assert_eq!(count(&to, &rows_in).await, rows, "{table}");
    }
    let missing = ExportScope {
        tables: vec![table("nothing", true, true)],
        ..whole_database()
    };
    let missing = ExportScope {
        whole_database: false,
        ..missing
    };
    let error = driver.left_out(copy, &missing).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::TableNotFound);
    server.drop_database(copy).await;
    server.drop_database(source).await;
}
