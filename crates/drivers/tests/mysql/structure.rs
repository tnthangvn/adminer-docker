use std::time::{Duration, Instant};

use ig_core::{ErrorCode, GraphForeignKey, GraphTableKind, Identity, Structure, TableKind};

use crate::support::{Fixture, ITEM, SHOP, is_mariadb, run_with_client};

impl Fixture {
    pub async fn structure(&self, table: &str) -> Structure {
        let structure = self.driver.structure(self.table(table)).await;
        structure.unwrap_or_else(|error| panic!("{table}: {error:?}"))
    }
}

fn key<'a>(keys: &'a [GraphForeignKey], name: &str) -> &'a GraphForeignKey {
    keys.iter().find(|key| key.name == name).unwrap()
}

#[tokio::test]
async fn draws_tables_and_foreign_keys() {
    let setup = "DROP DATABASE IF EXISTS ig_test_graph_other; CREATE DATABASE ig_test_graph_other;
        CREATE TABLE ig_test_graph_other.place (id int PRIMARY KEY);
        CREATE TABLE person (
            id bigint PRIMARY KEY, manager_id bigint, place_id int, note varchar(10) NOT NULL,
            CONSTRAINT person_manager FOREIGN KEY (manager_id) REFERENCES person (id),
            CONSTRAINT person_place FOREIGN KEY (place_id) REFERENCES ig_test_graph_other.place (id)
        );
        CREATE TABLE profile (person_id bigint PRIMARY KEY,
            CONSTRAINT profile_person FOREIGN KEY (person_id) REFERENCES person (id)
                ON DELETE CASCADE ON UPDATE CASCADE);
        CREATE TABLE badge (id int, person_id bigint, other_id bigint, UNIQUE (person_id), UNIQUE (other_id, id),
            CONSTRAINT badge_person FOREIGN KEY (person_id) REFERENCES person (id),
            CONSTRAINT badge_other FOREIGN KEY (other_id) REFERENCES person (id) ON DELETE SET NULL);
        CREATE TABLE tag (kind varchar(5), code varchar(5), PRIMARY KEY (code, kind));
        CREATE TABLE person_tag (person_id bigint, code varchar(5), kind varchar(5), PRIMARY KEY (person_id, code, kind),
            CONSTRAINT person_tag_tag FOREIGN KEY (code, kind) REFERENCES tag (code, kind));
        CREATE TABLE sale (id int) PARTITION BY HASH (id) PARTITIONS 2;
        CREATE VIEW person_view AS SELECT * FROM person";
    let Some(mut fixture) = Fixture::new("ig_test_graph", setup).await else {
        return;
    };

    let graph = fixture.driver.graph("ig_test_graph", "-").await.unwrap();

    let tables: Vec<_> = graph
        .tables
        .iter()
        .map(|table| (table.name.as_str(), table.kind))
        .collect();
    assert_eq!(
        tables,
        [
            ("badge", GraphTableKind::Table),
            ("person", GraphTableKind::Table),
            ("person_tag", GraphTableKind::Table),
            ("profile", GraphTableKind::Table),
            ("sale", GraphTableKind::PartitionedTable),
            ("tag", GraphTableKind::Table),
        ]
    );
    let person: Vec<_> = graph.tables[1]
        .columns
        .iter()
        .map(|column| (column.name.as_str(), column.primary_key, column.nullable))
        .collect();
    assert_eq!(
        person,
        [
            ("id", true, false),
            ("manager_id", false, true),
            ("place_id", false, true),
            ("note", false, false),
        ]
    );
    let keys = &graph.foreign_keys;
    assert_eq!(keys.len(), 6);
    let place = key(keys, "person_place");
    assert_eq!(place.referenced_schema, "ig_test_graph_other");
    assert_eq!(key(keys, "person_manager").referenced_schema, "-");
    let pair = key(keys, "person_tag_tag");
    assert_eq!(pair.columns, ["code", "kind"]);
    assert_eq!(pair.referenced_columns, ["code", "kind"]);
    let rules = |name| {
        let key = key(keys, name);
        (key.on_delete.as_str(), key.on_update.as_str())
    };
    assert_eq!(rules("profile_person"), ("CASCADE", "CASCADE"));
    assert_eq!(rules("badge_other").0, "SET NULL");
    assert!(["NO ACTION", "RESTRICT"].contains(&rules("person_manager").0));
    let unique: Vec<_> = keys
        .iter()
        .filter(|key| key.unique)
        .map(|key| key.name.as_str())
        .collect();
    assert_eq!(unique, ["badge_person", "profile_person"]);
    let structure = fixture.structure("person").await;
    let reference = structure.columns[2].column.references.as_ref().unwrap();
    assert_eq!(reference.schema, "ig_test_graph_other");
    fixture
        .run("DROP TABLE person_tag, profile, badge, person; DROP DATABASE ig_test_graph_other")
        .await;
    fixture.drop().await;
}

#[tokio::test]
async fn lists_foreign_keys_of_other_databases() {
    let setup = "CREATE TABLE parent (id int, other int, PRIMARY KEY (id, other));
        CREATE TABLE near (id int, other int, CONSTRAINT same FOREIGN KEY (id, other)
            REFERENCES parent (id, other))";
    let Some(mut fixture) = Fixture::new("ig_test_near", setup).await else {
        return;
    };
    let mut away: Vec<_> = (0..300)
        .map(|i| format!("CREATE TABLE ig_test_far.t{i} (id int PRIMARY KEY, a int, KEY (a))"))
        .collect();
    away.insert(
        0,
        "DROP DATABASE IF EXISTS ig_test_far; CREATE DATABASE ig_test_far;
        DROP DATABASE IF EXISTS ig_test_hidden; CREATE DATABASE ig_test_hidden"
            .to_owned(),
    );
    for (database, table) in [
        ("ig_test_far", "near"),
        ("ig_test_far", "z"),
        ("ig_test_hidden", "near"),
    ] {
        away.push(format!(
            "CREATE TABLE {database}.{table} (b int, a int, CONSTRAINT same_{table}_{database}
                FOREIGN KEY (b, a) REFERENCES ig_test_near.parent (id, other))"
        ));
    }
    fixture.run(&away.join(";")).await;
    let limited = fixture
        .open_as(
            "ig_neighbour",
            &["SELECT ON ig_test_near.*", "SELECT ON ig_test_far.*"],
        )
        .await;

    let near = ("-", "near", ["id", "other"]);
    let far = [
        ("ig_test_far", "near", ["b", "a"]),
        ("ig_test_far", "z", ["b", "a"]),
    ];
    let hidden = ("ig_test_hidden", "near", ["b", "a"]);
    for (reader, expected) in [
        (&fixture, vec![near, far[0], far[1], hidden]),
        (&limited, vec![near, far[0], far[1]]),
    ] {
        let structure = reader.structure("parent").await;
        let found: Vec<_> = structure
            .referenced_by
            .iter()
            .map(|key| {
                assert_eq!(key.referenced_columns, ["id", "other"]);
                let columns = [key.columns[0].as_str(), key.columns[1].as_str()];
                (key.schema.as_str(), key.table.as_str(), columns)
            })
            .collect();
        assert_eq!(found, expected);
    }
    let mut elapsed = Duration::MAX;
    for _ in 0..5 {
        let started = Instant::now();
        fixture.structure("parent").await;
        elapsed = elapsed.min(started.elapsed());
    }
    println!("structure beside 300 tables: {elapsed:?}");
    assert!(elapsed < Duration::from_millis(200), "{elapsed:?}");
    fixture
        .run("DROP DATABASE ig_test_far; DROP DATABASE ig_test_hidden; DROP USER ig_neighbour")
        .await;
    fixture.drop().await;
}

#[tokio::test]
async fn draws_300_tables_quickly() {
    let setup: Vec<_> = (0..300)
        .map(|i| {
            let columns: Vec<_> = (0..10).map(|c| format!("c{c} int")).collect();
            let columns = columns.join(", ");
            let parent = if i == 0 { 0 } else { i - 1 };
            format!("CREATE TABLE t{i} (id int PRIMARY KEY, {columns}, FOREIGN KEY (c0) REFERENCES t{parent} (id))")
        })
        .collect();
    let Some(fixture) = Fixture::new("ig_test_graph_many", &setup.join(";")).await else {
        return;
    };
    fixture
        .driver
        .tables("ig_test_graph_many", "-")
        .await
        .unwrap();

    let mut elapsed = Duration::MAX;
    for _ in 0..5 {
        let started = Instant::now();
        let graph = fixture.driver.graph("ig_test_graph_many", "-").await;
        elapsed = elapsed.min(started.elapsed());
        let graph = graph.unwrap();
        assert_eq!((graph.tables.len(), graph.foreign_keys.len()), (300, 300));
    }
    println!("graph of 300 tables: {elapsed:?}");
    assert!(elapsed < Duration::from_millis(300), "{elapsed:?}");
    fixture.drop().await;
}

#[tokio::test]
async fn describes_a_table() {
    let Some(fixture) = Fixture::new("ig_test_structure", SHOP).await else {
        return;
    };

    let item = fixture.structure(ITEM).await;
    let customer = fixture.structure("customer").await;
    let sale = fixture.structure("sale").await;
    let view = fixture.structure("item_view").await;

    assert_eq!(item.kind, TableKind::Table);
    assert_eq!(
        customer.comment.as_deref(),
        Some("Khách 'hàng'\nthứ \\ hai")
    );
    let column = |structure: &Structure, name: &str| {
        let mut columns = structure.columns.iter();
        columns
            .find(|column| column.column.name == name)
            .unwrap()
            .clone()
    };
    let name = column(&customer, "name");
    assert_eq!(name.column.comment.as_deref(), Some("Tên\n'khách' \\"));
    assert_eq!(name.collation.as_deref(), Some("latin1_bin"));
    assert_eq!(column(&customer, "region").collation, None);
    assert_eq!(column(&item, "id").identity, Some(Identity::ByDefault));
    assert_eq!(column(&item, "id").default, None);
    let defaults: Vec<_> = item
        .columns
        .iter()
        .filter_map(|column| Some((column.column.name.as_str(), column.default.as_deref()?)))
        .collect();
    println!("{defaults:?}");
    for (name, expected) in [
        ("price", "1.50"),
        ("qty", "-5"),
        ("flag", "1"),
        ("state", "'it''s'"),
        ("bits", "b'101'"),
    ] {
        assert_eq!(column(&item, name).default.as_deref(), Some(expected));
    }
    let made = column(&item, "made").default.unwrap().to_lowercase();
    assert_eq!(made, "current_timestamp(3)");
    assert!(column(&item, "total").column.generated && column(&item, "twice").column.generated);
    assert!(!column(&item, "token").column.generated);

    let index = |name: &str| {
        let mut indexes = item.indexes.iter();
        indexes.find(|index| index.name == name).unwrap()
    };
    assert!(item.indexes[0].primary && item.indexes[0].unique);
    assert_eq!(index("Mã, (số)").columns, ["customer_code", "qty"]);
    assert!(index("Mã, (số)").unique);
    assert_eq!(index("note_words").method, "fulltext");
    assert_eq!(index("spot_area").method, "spatial");
    assert_eq!(index("parent").method, "btree");
    assert_eq!(item.checks.len(), 1);
    assert_eq!(item.checks[0].name, "positive");
    let keys: Vec<_> = item
        .foreign_keys
        .iter()
        .map(|key| {
            (
                key.name.as_str(),
                key.columns.len(),
                key.on_delete.as_str(),
                key.on_update.as_str(),
            )
        })
        .collect();
    let (restrict, _) = ("NO ACTION", ());
    assert_eq!(
        keys,
        [
            ("item_customer", 2, "CASCADE", restrict),
            ("item_parent", 1, "SET NULL", "CASCADE"),
        ]
    );
    let triggers: Vec<_> = item.triggers.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(triggers, ["audit_touch", "first_touch"]);
    assert!(item.triggers[0].definition.contains("Ghi lại; hai câu"));

    assert_eq!(customer.referenced_by.len(), 1);
    assert_eq!(customer.referenced_by[0].table, ITEM);
    assert_eq!(customer.referenced_by[0].columns.len(), 2);
    assert_eq!(sale.kind, TableKind::PartitionedTable);
    assert_eq!(sale.partitions, ["p2026", "other"]);
    let partition_key = sale.partition_key.unwrap();
    assert!(partition_key.starts_with("RANGE (year("), "{partition_key}");

    assert_eq!(view.kind, TableKind::View);
    let query = view.view_definition.unwrap();
    assert!(query.to_lowercase().starts_with("select "), "{query}");
    assert!(!view.create_sql.contains("DEFINER="), "{}", view.create_sql);
    let missing = fixture.driver.structure(fixture.table("missing")).await;
    assert_eq!(missing.unwrap_err().code, ErrorCode::TableNotFound);
    fixture.drop().await;
}

#[tokio::test]
async fn recreates_a_whole_database() {
    let Some(mut source) = Fixture::new("ig_test_source", SHOP).await else {
        return;
    };
    if is_mariadb() {
        source
            .run(
                "CREATE TABLE history (id int, a int INVISIBLE DEFAULT 1) WITH SYSTEM VERSIONING;
                CREATE TABLE typed (id uuid DEFAULT uuid(), ip inet6)",
            )
            .await;
    } else {
        source
            .run(
                "CREATE TABLE hidden (id int, note varchar(10), my_row int INVISIBLE,
                    KEY low ((lower(note)), id) INVISIBLE, CHECK (id > 1) NOT ENFORCED)",
            )
            .await;
    }
    let tables = source.driver.tables("ig_test_source", "-").await.unwrap();
    let mut names: Vec<_> = tables.iter().map(|table| table.name.as_str()).collect();
    names.sort_by_key(|name| (*name == "item_view", *name == ITEM));
    let mut expected = Vec::new();
    let mut script = String::new();
    for name in &names {
        let structure = source.structure(name).await;
        script.push_str(&structure.create_sql);
        script.push('\n');
        expected.push(structure);
    }

    let copy = Fixture::new("ig_test_copy", "").await.unwrap();
    run_with_client("ig_test_copy", &script).await;

    for (name, expected) in names.into_iter().zip(expected) {
        let mut actual = copy.structure(name).await;
        for text in [
            Some(&mut actual.create_sql),
            actual.view_definition.as_mut(),
        ]
        .into_iter()
        .flatten()
        {
            *text = text.replace("ig_test_copy", "ig_test_source");
        }
        assert_eq!(actual.create_sql, expected.create_sql, "{name}");
        assert_eq!(actual, expected, "{name}");
    }
    source.drop().await;
    copy.drop().await;
}
