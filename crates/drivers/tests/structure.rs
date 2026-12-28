mod support;

use std::{collections::HashSet, sync::Arc, time::Instant};

use ig_core::{
    ErrorCode, GraphForeignKey, GraphTableKind, Identity, SqlDriver, Structure, TableKind,
    TablePath,
};
use support::{Server, open, quote};
use tokio_postgres::{Client, error::ErrorPosition};

const SHOP: &str = include_str!("support/shop.sql");

async fn structure(
    driver: &Arc<dyn SqlDriver>,
    database: &str,
    schema: &str,
    table: &str,
) -> Structure {
    let path = TablePath {
        database,
        schema,
        table,
    };
    driver.structure(path).await.unwrap()
}

async fn run(client: &Client, script: &str) {
    if let Err(error) = client.batch_execute(script).await {
        let place = match error.as_db_error().and_then(|error| error.position()) {
            Some(ErrorPosition::Original(position)) => *position as usize,
            _ => 1,
        };
        let rest: String = script.chars().skip(place - 1).take(300).collect();
        panic!("{error:?}\n{rest}");
    }
}

fn without_references(mut structure: Structure) -> Structure {
    structure.referenced_by.clear();
    structure
}

fn needs_another_table(statement: &str) -> bool {
    statement.contains(" FOREIGN KEY ")
        || statement.contains(" ATTACH PARTITION ")
        || statement.contains(" INHERIT ")
        || statement.starts_with("COMMENT ON CONSTRAINT ")
}

fn merge(structures: &[Structure]) -> String {
    let mut seen = HashSet::new();
    let (last, first): (Vec<_>, Vec<_>) = structures
        .iter()
        .flat_map(|structure| structure.create_sql.split("\n\n"))
        .filter(|statement| !statement.contains(" PARTITION OF ") && seen.insert(*statement))
        .partition(|statement| needs_another_table(statement));
    [first, last].concat().join("\n\n")
}

fn key<'a>(keys: &'a [GraphForeignKey], name: &str) -> &'a GraphForeignKey {
    keys.iter().find(|key| key.name == name).unwrap()
}

#[tokio::test]
async fn draws_tables_and_foreign_keys() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_test_graph";
    let client = server.create_database(name).await;
    run(
        &client,
        r#"CREATE SCHEMA other;
        CREATE TABLE other.place (id int PRIMARY KEY);
        CREATE DOMAIN filled AS text NOT NULL;
        CREATE TABLE person (
            id bigint PRIMARY KEY, manager_id bigint REFERENCES person, place_id int REFERENCES other.place,
            note filled, "Tên ""lạ""" varchar(20)
        );
        CREATE TABLE profile (
            person_id bigint PRIMARY KEY REFERENCES person ON DELETE CASCADE ON UPDATE SET NULL
        );
        CREATE TABLE badge (
            id int PRIMARY KEY,
            person_id bigint REFERENCES person,
            active_person_id bigint REFERENCES person,
            lower_person_id bigint REFERENCES person
        );
        CREATE UNIQUE INDEX ON badge (person_id) INCLUDE (id);
        CREATE UNIQUE INDEX ON badge (active_person_id) WHERE active_person_id > 0;
        CREATE UNIQUE INDEX ON badge ((lower_person_id + 1));
        CREATE TABLE tag (kind text, code text, PRIMARY KEY (code, kind));
        CREATE TABLE person_tag (
            person_id bigint REFERENCES person, code text, kind text,
            PRIMARY KEY (person_id, code, kind),
            CONSTRAINT person_tag_tag FOREIGN KEY (kind, code) REFERENCES tag (kind, code)
        );
        CREATE TABLE left_side (id int PRIMARY KEY, right_id int);
        CREATE TABLE right_side (id int PRIMARY KEY, left_id int REFERENCES left_side);
        ALTER TABLE left_side ADD CONSTRAINT left_right FOREIGN KEY (right_id) REFERENCES right_side;
        CREATE TABLE event (id int, day date, person_id bigint REFERENCES person, PRIMARY KEY (id, day))
            PARTITION BY RANGE (day);
        CREATE TABLE event_2026 PARTITION OF event FOR VALUES FROM ('2026-01-01') TO ('2027-01-01')
            PARTITION BY LIST (id);
        CREATE TABLE event_2026_one PARTITION OF event_2026 FOR VALUES IN (1);
        CREATE TABLE event_note (
            event_id int, day date,
            CONSTRAINT event_note_event FOREIGN KEY (event_id, day) REFERENCES event
        );
        CREATE TABLE nothing ();
        CREATE VIEW person_view AS SELECT * FROM person;"#,
    )
    .await;

    let graph = server
        .driver(name)
        .await
        .graph(name, "public")
        .await
        .unwrap();

    let tables: Vec<_> = graph
        .tables
        .iter()
        .map(|table| table.name.as_str())
        .collect();
    assert_eq!(
        tables,
        [
            "badge",
            "event",
            "event_note",
            "left_side",
            "nothing",
            "person",
            "person_tag",
            "profile",
            "right_side",
            "tag"
        ]
    );
    let table = |name| {
        graph
            .tables
            .iter()
            .find(|table| table.name == name)
            .unwrap()
    };
    assert_eq!(table("event").kind, GraphTableKind::PartitionedTable);
    assert_eq!(table("person").kind, GraphTableKind::Table);
    assert!(table("nothing").columns.is_empty());
    let columns: Vec<_> = table("person")
        .columns
        .iter()
        .map(|column| {
            (
                column.name.as_str(),
                column.type_name.as_str(),
                column.nullable,
                column.primary_key,
            )
        })
        .collect();
    assert_eq!(
        columns,
        [
            ("id", "bigint", false, true),
            ("manager_id", "bigint", true, false),
            ("place_id", "integer", true, false),
            ("note", "filled", false, false),
            (r#"Tên "lạ""#, "character varying(20)", true, false),
        ]
    );

    let keys = &graph.foreign_keys;
    assert_eq!(keys.len(), 12);
    let tags = key(keys, "person_tag_tag");
    assert_eq!(tags.columns, ["kind", "code"]);
    assert_eq!(tags.referenced_columns, ["kind", "code"]);
    let rules = |name| {
        let key = key(keys, name);
        (key.on_delete.as_str(), key.on_update.as_str())
    };
    assert_eq!(rules("person_tag_tag"), ("NO ACTION", "NO ACTION"));
    assert_eq!(rules("profile_person_id_fkey"), ("CASCADE", "SET NULL"));
    let own = key(keys, "person_manager_id_fkey");
    assert_eq!(
        (own.table.as_str(), own.referenced_table.as_str()),
        ("person", "person")
    );
    let place = key(keys, "person_place_id_fkey");
    assert_eq!(
        (
            place.referenced_schema.as_str(),
            place.referenced_table.as_str()
        ),
        ("other", "place")
    );
    assert_eq!(key(keys, "left_right").referenced_table, "right_side");
    assert_eq!(
        key(keys, "right_side_left_id_fkey").referenced_table,
        "left_side"
    );
    let unique: Vec<_> = keys
        .iter()
        .filter(|key| key.unique)
        .map(|key| key.name.as_str())
        .collect();
    assert_eq!(unique, ["badge_person_id_fkey", "profile_person_id_fkey"]);

    let missing = server.driver(name).await.graph(name, "missing").await;
    assert!(missing.unwrap().tables.is_empty());
    server.drop_database(name).await;
}

#[tokio::test]
async fn draws_300_tables_quickly() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_test_large_graph";
    let client = server.create_database(name).await;
    run(
        &client,
        "DO $$ BEGIN
            FOR i IN 1..300 LOOP
                EXECUTE format(
                    'CREATE TABLE t%s (id bigint PRIMARY KEY, parent_id bigint %s, %s)',
                    i,
                    CASE WHEN i > 1 THEN 'REFERENCES t' || (i / 2) END,
                    (SELECT string_agg(format('c%s varchar(50)', n), ', ') FROM generate_series(1, 18) n)
                );
            END LOOP;
        END $$",
    )
    .await;
    let driver = server.driver(name).await;
    driver.graph(name, "public").await.unwrap();

    let started = Instant::now();
    let graph = driver.graph(name, "public").await.unwrap();
    let elapsed = started.elapsed();

    println!("graph of 300 tables: {elapsed:?}");
    let started = Instant::now();
    structure(&driver, name, "public", "t2").await;
    println!("structure among 300 tables: {:?}", started.elapsed());
    assert_eq!(graph.tables.len(), 300);
    assert!(graph.tables.iter().all(|table| table.columns.len() == 20));
    assert_eq!(graph.foreign_keys.len(), 299);
    assert!(elapsed.as_millis() < 300, "{elapsed:?}");
    server.drop_database(name).await;
}

#[tokio::test]
async fn describes_a_table() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_test_structure";
    let client = server.create_database(name).await;
    run(&client, SHOP).await;
    let driver = server.driver(name).await;

    let item = structure(&driver, name, "Bán hàng", "order \"item\"").await;
    let sale = structure(&driver, name, "Bán hàng", "sale").await;
    let sale_part = structure(&driver, name, "Bán hàng", "sale_2026").await;
    let customer = structure(&driver, name, "public", "customer").await;

    assert_eq!(item.kind, TableKind::Table);
    assert_eq!(item.comment.as_deref(), Some("Dòng 'hàng'\nthứ hai \\ hết"));
    let column = |structure: &Structure, name: &str| {
        structure
            .columns
            .iter()
            .find(|column| column.column.name == name)
            .unwrap()
            .clone()
    };
    assert_eq!(column(&item, "id").identity, Some(Identity::Always));
    assert_eq!(column(&item, "line").identity, Some(Identity::ByDefault));
    assert_eq!(column(&item, "code").collation.as_deref(), Some("C"));
    assert_eq!(
        column(&item, "total").default.as_deref(),
        Some("((price)::numeric * qty)")
    );
    assert!(column(&item, "total").column.generated);
    assert_eq!(
        column(&item, "note").default.as_deref(),
        Some("'it''s'::text")
    );

    let index = |name: &str| {
        item.indexes
            .iter()
            .find(|index| index.name == name)
            .unwrap()
    };
    assert!(item.indexes[0].primary);
    assert_eq!(index("item_expression").columns, ["lower(code)", "qty"]);
    assert!(
        index("item_partial")
            .definition
            .ends_with("WHERE (qty > (1)::numeric)")
    );
    assert_eq!(index("item_during").method, "gist");
    assert_eq!(item.checks.len(), 2);
    assert_eq!(
        item.foreign_keys[0].columns,
        ["customer_region", "customer_code"]
    );
    assert_eq!(item.foreign_keys[0].on_delete, "CASCADE");
    assert_eq!(item.foreign_keys[0].on_update, "NO ACTION");
    let triggers: Vec<_> = item
        .triggers
        .iter()
        .map(|trigger| trigger.name.as_str())
        .collect();
    assert_eq!(triggers, ["item_off", "item_touch"]);

    assert_eq!(customer.referenced_by.len(), 2);
    assert_eq!(customer.referenced_by[0].table, "order \"item\"");
    assert_eq!(customer.referenced_by[0].schema, "Bán hàng");

    assert_eq!(sale.kind, TableKind::PartitionedTable);
    assert_eq!(sale.partition_key.as_deref(), Some("RANGE (day)"));
    assert_eq!(sale.partitions, ["sale_2026", "sale_other"]);
    assert_eq!(sale.foreign_keys.len(), 1);
    assert_eq!(sale_part.partitions, ["sale_2026_vn"]);
    assert_eq!(sale_part.foreign_keys, sale.foreign_keys);

    let path = TablePath {
        database: name,
        schema: "public",
        table: "missing",
    };
    let error = driver.structure(path).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::TableNotFound);
    server.drop_database(name).await;
}

#[tokio::test]
async fn recreates_each_table_in_an_empty_database() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let source = "ig_test_source";
    let copy = "ig_test_copy";
    let client = server.create_database(source).await;
    run(&client, SHOP).await;
    let driver = server.driver(source).await;
    let tables = [
        ("public", "customer"),
        ("public", "standalone"),
        ("public", "remote"),
        ("public", "counted"),
        ("Bán hàng", "sale"),
    ];

    for (schema, table) in tables {
        let mut expected = structure(&driver, source, schema, table).await;
        let (referring, script): (Vec<_>, Vec<_>) = expected
            .create_sql
            .split("\n\n")
            .partition(|statement| statement.contains(" FOREIGN KEY "));
        let empty = server.create_database(copy).await;

        run(&empty, &script.join("\n\n")).await;

        let mut actual = structure(&server.driver(copy).await, copy, schema, table).await;
        if !referring.is_empty() {
            expected.create_sql = script.join("\n\n");
            expected.foreign_keys.clear();
            for column in &mut expected.columns {
                column.column.references = None;
            }
        }
        actual.referenced_by.clear();
        assert_eq!(actual, without_references(expected), "{schema}.{table}");
    }
    server.drop_database(source).await;
    server.drop_database(copy).await;
}

#[tokio::test]
async fn recreates_a_whole_database() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let source = "ig_test_all_source";
    let copy = "ig_test_all_copy";
    let client = server.create_database(source).await;
    run(&client, SHOP).await;
    let driver = server.driver(source).await;
    let tables = [
        ("public", "customer"),
        ("public", "standalone"),
        ("public", "remote"),
        ("public", "counted"),
        ("public", "base"),
        ("public", "derived"),
        ("Bán hàng", "order \"item\""),
        ("Bán hàng", "sale"),
        ("Bán hàng", "sale_2026"),
        ("Bán hàng", "sale_other"),
        ("Bán hàng", "sale_2026_vn"),
        ("public", "left_side"),
        ("public", "right_side"),
        ("public", "item_view"),
        ("public", "item_copy"),
    ];
    let mut expected = Vec::new();
    for (schema, table) in tables {
        expected.push(structure(&driver, source, schema, table).await);
    }

    let empty = server.create_database(copy).await;
    run(&empty, &merge(&expected)).await;

    let driver = server.driver(copy).await;
    for ((schema, table), expected) in tables.into_iter().zip(expected) {
        let actual = structure(&driver, copy, schema, table).await;
        assert_eq!(actual, expected, "{schema}.{table}");
    }
    server.drop_database(source).await;
    server.drop_database(copy).await;
}

#[tokio::test]
async fn needs_no_privilege_on_the_tables() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_test_reader";
    let client = server.create_database(name).await;
    run(&client, SHOP).await;
    let mut login = server.login(Some(name));
    run(
        &server.admin,
        &format!(
            "DROP ROLE IF EXISTS ig_test_reader; CREATE ROLE ig_test_reader LOGIN PASSWORD {}",
            quote(&login.password).replace('"', "'")
        ),
    )
    .await;
    let owner = server.driver(name).await;
    login.username = "ig_test_reader".to_owned();
    let reader = open(login).await.unwrap().driver.sql().unwrap();

    for schema in ["public", "Bán hàng"] {
        let graph = reader.graph(name, schema).await.unwrap();
        assert_eq!(graph, owner.graph(name, schema).await.unwrap());
        for table in owner.tables(name, schema).await.unwrap() {
            let expected = structure(&owner, name, schema, &table.name).await;
            let actual = structure(&reader, name, schema, &table.name).await;
            assert_eq!(actual, expected, "{schema}.{}", table.name);
        }
    }
    server.drop_database(name).await;
}
