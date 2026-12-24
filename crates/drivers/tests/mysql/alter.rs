use ig_core::{
    AppError, ApprovedTableChange, ColumnDraft, DefaultDraft, ErrorCode, ForeignKeyDraft, Identity,
    IndexDraft, Structure, TableChange, TableChangePreview, TableDraft, TableMove,
};

use crate::support::{Fixture, ITEM, SHOP, is_mariadb, message};

impl Fixture {
    async fn draft(&self, table: &str) -> TableDraft {
        draft_of(table, self.structure(table).await)
    }

    async fn preview(
        &self,
        table: Option<&str>,
        draft: &TableDraft,
    ) -> Result<TableChangePreview, AppError> {
        self.driver
            .preview_table_change(&self.database, "-", &change(table, draft))
            .await
    }

    async fn apply(
        &self,
        table: Option<&str>,
        draft: &TableDraft,
    ) -> Result<Vec<String>, AppError> {
        let preview = self.preview(table, draft).await?;
        let applied = self.apply_expected(table, draft, &preview.statements).await;
        assert_eq!(
            applied.as_ref().unwrap_or(&preview.statements),
            &preview.statements
        );
        applied
    }

    async fn apply_expected(
        &self,
        table: Option<&str>,
        draft: &TableDraft,
        expected: &[String],
    ) -> Result<Vec<String>, AppError> {
        let approved = ApprovedTableChange {
            change: change(table, draft),
            expected_statements: expected.to_vec(),
        };
        let driver = &self.driver;
        let applied = driver.apply_table_change(&self.database, "-", &approved);
        Ok(applied.await?.statements)
    }
}

fn change(table: Option<&str>, draft: &TableDraft) -> TableChange {
    TableChange {
        table: table.map(str::to_owned),
        draft: draft.clone(),
    }
}

fn draft_of(name: &str, structure: Structure) -> TableDraft {
    let columns = structure.columns.into_iter().map(|column| ColumnDraft {
        original_name: Some(column.column.name.clone()),
        name: column.column.name,
        type_name: column.column.type_name,
        nullable: column.column.nullable,
        default: match column.default {
            Some(sql) => DefaultDraft::Expression { sql },
            None => DefaultDraft::None,
        },
        identity: column.identity.is_some(),
        comment: column.column.comment,
    });
    let indexes = structure.indexes.into_iter().map(|index| IndexDraft {
        original_name: Some(index.name.clone()),
        name: Some(index.name),
        columns: index.columns,
        unique: index.unique,
        primary: index.primary,
    });
    let foreign_keys = structure.foreign_keys.into_iter();
    let foreign_keys = foreign_keys.map(|key| ForeignKeyDraft {
        original_name: Some(key.name.clone()),
        name: Some(key.name),
        columns: key.columns,
        referenced_schema: key.referenced_schema,
        referenced_table: key.referenced_table,
        referenced_columns: key.referenced_columns,
        on_update: key.on_update,
        on_delete: key.on_delete,
    });
    TableDraft {
        name: name.to_owned(),
        comment: structure.comment,
        columns: columns.collect(),
        indexes: indexes.collect(),
        foreign_keys: foreign_keys.collect(),
    }
}

fn column(name: &str, type_name: &str) -> ColumnDraft {
    ColumnDraft {
        original_name: None,
        name: name.to_owned(),
        type_name: type_name.to_owned(),
        nullable: true,
        default: DefaultDraft::None,
        identity: false,
        comment: None,
    }
}

fn index(name: Option<&str>, columns: &[&str], unique: bool) -> IndexDraft {
    IndexDraft {
        original_name: None,
        name: name.map(str::to_owned),
        columns: columns.iter().map(|&name| name.to_owned()).collect(),
        unique,
        primary: false,
    }
}

fn foreign_key(columns: &[&str], table: &str, referenced: &[&str]) -> ForeignKeyDraft {
    let owned = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
    ForeignKeyDraft {
        original_name: None,
        name: None,
        columns: owned(columns),
        referenced_schema: "-".to_owned(),
        referenced_table: table.to_owned(),
        referenced_columns: owned(referenced),
        on_update: "NO ACTION".to_owned(),
        on_delete: "NO ACTION".to_owned(),
    }
}

fn value(text: &str) -> DefaultDraft {
    DefaultDraft::Value {
        text: text.to_owned(),
    }
}

fn expression(sql: &str) -> DefaultDraft {
    DefaultDraft::Expression {
        sql: sql.to_owned(),
    }
}

fn find<'a>(draft: &'a mut TableDraft, name: &str) -> &'a mut ColumnDraft {
    let mut columns = draft.columns.iter_mut();
    columns.find(|column| column.name == name).unwrap()
}

#[tokio::test]
async fn an_unchanged_draft_changes_nothing() {
    let Some(fixture) = Fixture::new("ig_test_unchanged", SHOP).await else {
        return;
    };
    for table in ["customer", ITEM, "audit", "sale"] {
        let mut draft = fixture.draft(table).await;
        let preview = fixture.preview(Some(table), &draft).await.unwrap();
        assert_eq!(preview.statements, Vec::<String>::new(), "{table}");
        assert!(!preview.destructive);
        if table == ITEM {
            find(&mut draft, "price").default = value("1.50");
            find(&mut draft, "state").default = value("it's");
            find(&mut draft, "flag").default = expression("1");
            find(&mut draft, "bits").default = value("101");
            find(&mut draft, "qty").type_name.make_ascii_uppercase();
            let preview = fixture.preview(Some(table), &draft).await.unwrap();
            assert_eq!(preview.statements, Vec::<String>::new());
        }
    }
    let view = fixture.draft("item_view").await;
    let error = fixture.preview(Some("item_view"), &view).await;
    assert_eq!(message(error.unwrap_err()), "'item_view' is a view");
    fixture.drop().await;
}

#[tokio::test]
async fn creates_a_table() {
    let setup = "CREATE TABLE place (id int PRIMARY KEY)";
    let Some(fixture) = Fixture::new("ig_test_create", setup).await else {
        return;
    };
    let name = "Đơn `hàng` 'x' \"y\"";
    let draft = TableDraft {
        name: name.to_owned(),
        comment: Some("It's \\ ghi chú".to_owned()),
        columns: vec![
            ColumnDraft {
                identity: true,
                ..column("id", "bigint")
            },
            ColumnDraft {
                nullable: false,
                default: value(r"it's \ ok"),
                comment: Some("Tên".to_owned()),
                ..column("Tên `lạ`", "varchar(50)")
            },
            ColumnDraft {
                default: expression("now(3)"),
                ..column("select", "datetime(3)")
            },
            ColumnDraft {
                default: value("dài"),
                ..column("long", "text")
            },
            ColumnDraft {
                default: value("true"),
                ..column("flag", "tinyint(1)")
            },
            ColumnDraft {
                default: expression("uuid()"),
                ..column("token", "varchar(36)")
            },
            ColumnDraft {
                default: value("0110"),
                ..column("bits", "bit(4)")
            },
            column("data", "json"),
            column("place_id", "int"),
            column("parent_id", "bigint"),
            ColumnDraft {
                default: expression("CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP"),
                ..column("touched", "timestamp")
            },
        ],
        indexes: vec![
            IndexDraft {
                primary: true,
                ..index(None, &["id"], true)
            },
            index(Some("giá"), &["flag", "select"], false),
            index(None, &["Tên `lạ`"], true),
        ],
        foreign_keys: vec![
            ForeignKeyDraft {
                on_delete: "SET NULL".to_owned(),
                ..foreign_key(&["place_id"], "place", &["id"])
            },
            ForeignKeyDraft {
                name: Some("cha".to_owned()),
                ..foreign_key(&["parent_id"], name, &["id"])
            },
        ],
    };

    fixture.apply(None, &draft).await.unwrap();

    let structure = fixture.structure(name).await;
    assert_eq!(structure.comment, draft.comment);
    let column = |name: &str| {
        let mut columns = structure.columns.iter();
        columns.find(|column| column.column.name == name).unwrap()
    };
    assert_eq!(column("id").identity, Some(Identity::ByDefault));
    assert!(!column("id").column.nullable && column("id").column.primary_key);
    let named = column("Tên `lạ`");
    assert_eq!(named.default.as_deref(), Some(r"'it''s \\ ok'"));
    assert_eq!(named.column.comment.as_deref(), Some("Tên"));
    assert_eq!(column("flag").default.as_deref(), Some("1"));
    assert_eq!(column("bits").default.as_deref(), Some("b'110'"));
    assert!(
        structure
            .create_sql
            .to_lowercase()
            .contains("on update current_timestamp")
    );
    assert_eq!(
        structure
            .indexes
            .iter()
            .filter(|index| index.unique)
            .count(),
        2
    );
    let mut keys: Vec<_> = structure
        .foreign_keys
        .iter()
        .map(|key| (key.referenced_table.as_str(), key.on_delete.as_str()))
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, [("place", "SET NULL"), (name, "NO ACTION")]);
    let again = draft_of(name, structure);
    let preview = fixture.preview(Some(name), &again).await.unwrap();
    assert_eq!(preview.statements, Vec::<String>::new());
    let error = fixture.preview(None, &draft).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::TableExists);
    fixture.drop().await;
}

#[tokio::test]
async fn changes_columns_indexes_and_foreign_keys() {
    let setup = "CREATE TABLE place (id int PRIMARY KEY, code varchar(9) UNIQUE); INSERT INTO place VALUES (7, 'x');
        CREATE TABLE t (
            id int NOT NULL, old_name varchar(20) CHARACTER SET latin1 COMMENT 'Cũ', note varchar(10) DEFAULT 'x',
            place_id int, gone int, stamp timestamp NULL ON UPDATE CURRENT_TIMESTAMP, body json,
            UNIQUE KEY t_note (note), KEY t_part (old_name(5) DESC) COMMENT 'Chú',
            CONSTRAINT t_place FOREIGN KEY (place_id) REFERENCES place (id)
        ) COMMENT 'Cũ';
        INSERT INTO t (id, old_name, note, place_id, gone) VALUES (1, 'một', 'n', 7, 5)";
    let setup = setup.replace("'một'", "'mot'");
    let Some(mut fixture) = Fixture::new("ig_test_change", &setup).await else {
        return;
    };
    let mut draft = fixture.draft("t").await;
    draft.name = "đổi".to_owned();
    draft.comment = Some("Mới".to_owned());
    draft.columns.retain(|column| column.name != "gone");
    find(&mut draft, "id").type_name = "bigint".to_owned();
    find(&mut draft, "id").identity = true;
    find(&mut draft, "old_name").name = "Tên mới".to_owned();
    let note = find(&mut draft, "note");
    note.nullable = false;
    note.default = value("it's");
    draft.columns.insert(1, column("second", "int"));
    draft.columns.push(ColumnDraft {
        default: expression("curdate()"),
        ..column("last", "date")
    });
    for index in &mut draft.indexes {
        match index.name.as_deref() {
            Some("t_note") => index.name = Some("t_ghi_chú".to_owned()),
            Some("t_part") => index.columns = vec!["Tên mới".to_owned(), "second".to_owned()],
            _ => {}
        }
    }
    draft.indexes.push(IndexDraft {
        primary: true,
        ..index(None, &["id"], true)
    });
    draft.foreign_keys[0].on_delete = "CASCADE".to_owned();

    let preview = fixture.preview(Some("t"), &draft).await.unwrap();
    println!("{}", preview.statements.join("\n"));
    assert!(preview.destructive);
    assert_eq!(preview.statements.len(), 3);
    fixture.apply(Some("t"), &draft).await.unwrap();

    let after = fixture.structure("đổi").await;
    let names: Vec<_> = after
        .columns
        .iter()
        .map(|c| c.column.name.as_str())
        .collect();
    let expected = [
        "id",
        "second",
        "Tên mới",
        "note",
        "place_id",
        "stamp",
        "body",
        "last",
    ];
    assert_eq!(names, expected);
    let sql = &after.create_sql;
    assert!(
        sql.contains("`Tên mới` varchar(20) CHARACTER SET latin1"),
        "{sql}"
    );
    assert!(
        sql.contains("COMMENT 'Cũ'") && sql.contains("COMMENT='Mới'"),
        "{sql}"
    );
    assert!(
        sql.to_lowercase().contains("on update current_timestamp"),
        "{sql}"
    );
    assert!(
        sql.contains("(`Tên mới`(5) DESC,`second`) COMMENT 'Chú'"),
        "{sql}"
    );
    assert!(sql.contains("UNIQUE KEY `t_ghi_chú` (`note`)"), "{sql}");
    assert!(
        sql.contains("REFERENCES `place` (`id`) ON DELETE CASCADE"),
        "{sql}"
    );
    let row = "SELECT concat_ws('|', id, `Tên mới`, note, place_id) FROM `đổi`";
    assert_eq!(fixture.single(row).await, "1|mot|n|7");
    let draft = fixture.draft("đổi").await;
    let preview = fixture.preview(Some("đổi"), &draft).await.unwrap();
    assert_eq!(preview.statements, Vec::<String>::new());
    fixture.drop().await;
}

#[tokio::test]
async fn swaps_the_names_of_two_columns() {
    let setup =
        "CREATE TABLE t (a int, b varchar(5), KEY a_key (a)); INSERT INTO t VALUES (1, 'x')";
    let Some(mut fixture) = Fixture::new("ig_test_swap", setup).await else {
        return;
    };
    let mut draft = fixture.draft("t").await;
    draft.columns[0].name = "b".to_owned();
    draft.columns[1].name = "a".to_owned();
    draft.indexes[0].columns = vec!["b".to_owned()];

    let statements = fixture.apply(Some("t"), &draft).await.unwrap();

    assert_eq!(statements.len(), 1, "{statements:?}");
    let row = "SELECT concat(b + 1, a) FROM t";
    assert_eq!(fixture.single(row).await, "2x");
    assert_eq!(fixture.structure("t").await.indexes[0].columns, ["b"]);
    fixture.drop().await;
}

#[tokio::test]
async fn renames_columns_that_have_a_check() {
    let check = if is_mariadb() {
        " CHECK (n > 0 AND '`n`' <> 'n')"
    } else {
        ""
    };
    let setup = format!(
        "CREATE TABLE t (id int PRIMARY KEY, `bo``dy` json NOT NULL, other json, n int{check});
        INSERT INTO t VALUES (1, '{{\"a\": 1}}', '[2]', 3)"
    );
    let Some(mut fixture) = Fixture::new("ig_test_rename_json", &setup).await else {
        return;
    };
    let rename = async |old: &str, new: &str, comment: Option<&str>| {
        let mut draft = fixture.draft("t").await;
        let column = find(&mut draft, old);
        column.name = new.to_owned();
        column.comment = comment.map(str::to_owned);
        fixture.apply(Some("t"), &draft).await.unwrap();
    };

    rename("bo`dy", "nội dung", None).await;
    rename("n", "count", Some("`n`")).await;
    let mut draft = fixture.draft("t").await;
    find(&mut draft, "nội dung").name = "swapped".to_owned();
    find(&mut draft, "other").name = "nội dung".to_owned();
    fixture.apply(Some("t"), &draft).await.unwrap();

    let row =
        "SELECT concat_ws('|', JSON_EXTRACT(swapped, '$.a'), JSON_EXTRACT(`nội dung`, '$[0]'),
        count) FROM t";
    assert_eq!(fixture.single(row).await, "1|2|3");
    let kinds: Vec<_> = fixture.structure("t").await.columns;
    let json = kinds
        .iter()
        .filter(|c| c.column.kind == ig_core::ColumnKind::Json);
    assert_eq!(json.count(), 2);
    for values in ["2, 'x', '1', 1", "2, '1', 'x', 1"] {
        let insert = format!("INSERT INTO t VALUES ({values})");
        let refused = mysql_async::prelude::Queryable::query_drop(&mut fixture.admin, insert).await;
        assert!(refused.is_err(), "{values}");
    }
    if is_mariadb() {
        let insert = "INSERT INTO t VALUES (2, '1', '1', 0)";
        let refused = mysql_async::prelude::Queryable::query_drop(&mut fixture.admin, insert).await;
        assert!(refused.is_err());
    }
    fixture.drop().await;
}

#[tokio::test]
async fn runs_nothing_but_the_wanted_change() {
    let Some(fixture) = Fixture::new("ig_test_minimal", SHOP).await else {
        return;
    };
    let before = fixture.structure(ITEM).await.create_sql;
    let mut draft = fixture.draft(ITEM).await;
    find(&mut draft, "day").comment = Some("Ngày".to_owned());

    let statements = fixture.apply(Some(ITEM), &draft).await.unwrap();

    assert_eq!(statements.len(), 1);
    assert_eq!(statements[0].matches("COLUMN").count(), 1);
    let after = fixture.structure(ITEM).await.create_sql;
    assert_eq!(after.replace(" COMMENT 'Ngày'", ""), before);

    let mut draft = fixture.draft("customer").await;
    draft.name = "khách".to_owned();
    let error = fixture.apply(Some("customer"), &draft).await;
    assert_eq!(
        error.unwrap(),
        ["ALTER TABLE `customer` RENAME TO `khách`;"]
    );
    let item = fixture.structure(ITEM).await;
    assert_eq!(item.foreign_keys[0].referenced_table, "khách");
    fixture.drop().await;
}

#[tokio::test]
async fn converts_types_and_warns_about_lost_values() {
    let setup = "CREATE TABLE t (a int, b varchar(20) CHARACTER SET latin1, c json, d varchar(9));
        INSERT INTO t VALUES (300, 'x', '{}', 'chữ')";
    let Some(mut fixture) = Fixture::new("ig_test_types", setup).await else {
        return;
    };
    for (name, type_name, destructive) in [
        ("a", "bigint", false),
        ("b", "varchar(40)", false),
        ("c", "longtext", !is_mariadb()),
        ("a", "varchar(20)", true),
    ] {
        let mut draft = fixture.draft("t").await;
        find(&mut draft, name).type_name = type_name.to_owned();
        let preview = fixture.preview(Some("t"), &draft).await.unwrap();
        assert_eq!(preview.destructive, destructive, "{name} {type_name}");
        fixture.apply(Some("t"), &draft).await.unwrap();
    }
    assert_eq!(
        fixture.single("SELECT concat(a, b, c) FROM t").await,
        "300x{}"
    );
    for (name, type_name) in [("a", "tinyint"), ("d", "int"), ("d", "varchar(1)")] {
        let mut draft = fixture.draft("t").await;
        find(&mut draft, name).type_name = type_name.to_owned();
        let error = fixture.apply(Some("t"), &draft).await.unwrap_err();
        println!("{}", message(error));
    }
    let mut draft = fixture.draft("t").await;
    find(&mut draft, "a").type_name = "int, DROP COLUMN b".to_owned();
    let error = fixture.preview(Some("t"), &draft).await.unwrap_err();
    assert_eq!(message(error), "Invalid column type: 'int, DROP COLUMN b'");
    fixture.drop().await;
}

#[tokio::test]
async fn reports_how_far_a_failed_change_got() {
    let setup = "CREATE TABLE place (id int PRIMARY KEY);
        CREATE TABLE t (id int, place_id int); INSERT INTO t VALUES (1, 99)";
    let Some(fixture) = Fixture::new("ig_test_halfway", setup).await else {
        return;
    };
    let mut draft = fixture.draft("t").await;
    draft.columns.push(column("extra", "int"));
    let key = foreign_key(&["place_id"], "place", &["id"]);
    draft.foreign_keys.push(key);

    let error = message(fixture.apply(Some("t"), &draft).await.unwrap_err());

    assert!(error.contains("foreign key constraint fails"), "{error}");
    let ending = "\n1 of 2 statements had already run and cannot be undone";
    assert!(error.ends_with(ending), "{error}");
    assert_eq!(fixture.structure("t").await.columns.len(), 3);
    fixture.drop().await;
}

#[tokio::test]
async fn refuses_a_table_that_changed_since_the_preview() {
    let setup = "CREATE TABLE t (id int, note varchar(10))";
    let Some(mut fixture) = Fixture::new("ig_test_stale", setup).await else {
        return;
    };
    let mut draft = fixture.draft("t").await;
    find(&mut draft, "note").type_name = "varchar(20)".to_owned();
    let preview = fixture.preview(Some("t"), &draft).await.unwrap();

    fixture
        .run("ALTER TABLE t MODIFY note varchar(10) NOT NULL DEFAULT 'theirs'")
        .await;
    let changed = fixture
        .apply_expected(Some("t"), &draft, &preview.statements)
        .await;
    assert_eq!(changed.unwrap_err().code, ErrorCode::TableChanged);
    fixture.run("ALTER TABLE t DROP note").await;
    let gone = fixture
        .apply_expected(Some("t"), &draft, &preview.statements)
        .await;
    assert_eq!(gone.unwrap_err().code, ErrorCode::TableChanged);
    fixture.run("DROP TABLE t").await;
    let missing = fixture
        .apply_expected(Some("t"), &draft, &preview.statements)
        .await;
    assert_eq!(missing.unwrap_err().code, ErrorCode::TableNotFound);
    fixture.drop().await;
}

#[tokio::test]
async fn lists_types_that_the_server_accepts() {
    let Some(fixture) = Fixture::new("ig_test_type_list", "").await else {
        return;
    };
    let driver = &fixture.driver;
    let types = driver.column_types("ig_test_type_list").await.unwrap();
    let names = types.groups.iter().flat_map(|group| &group.types);
    let mut draft = TableDraft {
        name: "every".to_owned(),
        comment: None,
        columns: names
            .enumerate()
            .map(|(index, name)| column(&format!("c{index}"), name))
            .collect(),
        indexes: vec![],
        foreign_keys: vec![],
    };
    for (index, function) in types.default_functions.iter().enumerate() {
        let default = expression(function);
        let name = format!("f{index}");
        let type_name = if index == 0 {
            "datetime"
        } else {
            "varchar(40)"
        };
        draft.columns.push(ColumnDraft {
            default,
            ..column(&name, type_name)
        });
    }

    fixture.apply(None, &draft).await.unwrap();

    let again = fixture.draft("every").await;
    let preview = fixture.preview(Some("every"), &again).await.unwrap();
    assert_eq!(preview.statements, Vec::<String>::new());
    let columns = driver
        .columns(fixture.table("every"))
        .await
        .unwrap()
        .columns;
    let json = columns.iter().filter(|c| c.type_name.contains("json"));
    assert_eq!(json.count(), usize::from(!is_mariadb()));

    let request = TableMove {
        tables: vec!["every".to_owned()],
        to_schema: "x".to_owned(),
    };
    for error in [
        driver.move_tables("ig_test_type_list", "-", &request).await,
        driver.create_schema("ig_test_type_list", "x").await,
        driver.drop_schema("ig_test_type_list", "-", true).await,
    ] {
        assert_eq!(error.unwrap_err().code, ErrorCode::Unsupported);
    }
    fixture.drop().await;
}
