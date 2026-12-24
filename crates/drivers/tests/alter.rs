mod support;

use std::{sync::Arc, time::Duration};

use ig_core::{
    AppError, ApprovedTableChange, ColumnDraft, DefaultDraft, ErrorCode, ForeignKeyDraft, Identity,
    IndexDraft, SqlDriver, Structure, TableChange, TableChangePreview, TableDraft, TableKind,
    TableMove, TablePath,
};
use support::Server;
use tokio_postgres::Client;

const SHOP: &str = include_str!("support/shop.sql");

struct Database {
    server: Server,
    name: &'static str,
    client: Client,
    driver: Arc<dyn SqlDriver>,
}

impl Database {
    async fn create(name: &'static str, setup: &str) -> Option<Self> {
        let server = Server::from_env().await?;
        let client = server.create_database(name).await;
        client.batch_execute(setup).await.unwrap();
        let driver = server.driver(name).await;
        Some(Self {
            server,
            name,
            client,
            driver,
        })
    }

    async fn structure(&self, schema: &str, table: &str) -> Structure {
        let path = TablePath {
            database: self.name,
            schema,
            table,
        };
        self.driver.structure(path).await.unwrap()
    }

    async fn draft(&self, schema: &str, table: &str) -> TableDraft {
        draft_of(table, self.structure(schema, table).await)
    }

    async fn preview(
        &self,
        schema: &str,
        table: Option<&str>,
        draft: &TableDraft,
    ) -> Result<TableChangePreview, AppError> {
        let change = change(table, draft);
        let driver = &self.driver;
        driver
            .preview_table_change(self.name, schema, &change)
            .await
    }

    async fn apply(
        &self,
        schema: &str,
        table: Option<&str>,
        draft: &TableDraft,
    ) -> Result<Vec<String>, AppError> {
        let preview = self.preview(schema, table, draft).await?;
        let applied = self
            .apply_expected(schema, table, draft, &preview.statements)
            .await?;
        assert_eq!(applied, preview.statements);
        Ok(applied)
    }

    async fn apply_expected(
        &self,
        schema: &str,
        table: Option<&str>,
        draft: &TableDraft,
        expected: &[String],
    ) -> Result<Vec<String>, AppError> {
        let approved = approved(table, draft, expected);
        let driver = &self.driver;
        let applied = driver
            .apply_table_change(self.name, schema, &approved)
            .await?;
        Ok(applied.statements)
    }

    async fn drop(self) {
        self.server.drop_database(self.name).await;
    }
}

fn change(table: Option<&str>, draft: &TableDraft) -> TableChange {
    TableChange {
        table: table.map(str::to_owned),
        draft: draft.clone(),
    }
}

fn approved(table: Option<&str>, draft: &TableDraft, expected: &[String]) -> ApprovedTableChange {
    ApprovedTableChange {
        change: change(table, draft),
        expected_statements: expected.to_vec(),
    }
}

fn draft_of(name: &str, structure: Structure) -> TableDraft {
    TableDraft {
        name: name.to_owned(),
        comment: structure.comment,
        columns: structure
            .columns
            .into_iter()
            .map(|column| ColumnDraft {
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
            })
            .collect(),
        indexes: structure
            .indexes
            .into_iter()
            .map(|index| IndexDraft {
                original_name: Some(index.name.clone()),
                name: Some(index.name),
                columns: index.columns,
                unique: index.unique,
                primary: index.primary,
            })
            .collect(),
        foreign_keys: structure
            .foreign_keys
            .into_iter()
            .map(|key| ForeignKeyDraft {
                original_name: Some(key.name.clone()),
                name: Some(key.name),
                columns: key.columns,
                referenced_schema: key.referenced_schema,
                referenced_table: key.referenced_table,
                referenced_columns: key.referenced_columns,
                on_update: key.on_update,
                on_delete: key.on_delete,
            })
            .collect(),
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

fn foreign_key(
    columns: &[&str],
    schema: &str,
    table: &str,
    referenced: &[&str],
) -> ForeignKeyDraft {
    let owned = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
    ForeignKeyDraft {
        original_name: None,
        name: None,
        columns: owned(columns),
        referenced_schema: schema.to_owned(),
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
    let Some(database) = Database::create("ig_test_unchanged", SHOP).await else {
        return;
    };
    let mut names = Vec::new();
    for schema in ["public", "Bán hàng"] {
        let tables = database.driver.tables(database.name, schema).await.unwrap();
        names.extend(tables.into_iter().map(|table| (schema, table.name)));
    }
    for partition in ["sale_2026", "sale_2026_vn", "sale_other"] {
        names.push(("Bán hàng", partition.to_owned()));
    }
    assert_eq!(names.len(), 15);

    for (schema, table) in names {
        let draft = database.draft(schema, &table).await;
        let preview = database
            .preview(schema, Some(&table), &draft)
            .await
            .unwrap();
        assert!(preview.statements.is_empty(), "{table}: {preview:?}");
        assert!(!preview.destructive);
    }
    database.drop().await;
}

#[tokio::test]
async fn an_equal_default_or_type_written_differently_changes_nothing() {
    let setup = r"CREATE TYPE state AS ENUM ('a\b');
        CREATE TABLE t (
            i int DEFAULT 5, n numeric(10, 2) DEFAULT -1.5, b bool DEFAULT true, s varchar(20) DEFAULT 'it''s',
            e state DEFAULT 'a\b', d timestamptz DEFAULT '2026-01-02 00:00+00'
        )";
    let Some(database) = Database::create("ig_test_equal", setup).await else {
        return;
    };
    let mut draft = database.draft("public", "t").await;
    for (name, type_name, default) in [
        ("i", "int4", "5"),
        ("n", "decimal(10,2)", "-1.5"),
        ("b", "bool", "true"),
        ("s", " VARCHAR ( 20 )", "it's"),
        ("e", "public.state", r"a\b"),
    ] {
        let column = find(&mut draft, name);
        column.type_name = type_name.to_owned();
        column.default = value(default);
    }

    let preview = database.preview("public", Some("t"), &draft).await.unwrap();

    assert_eq!(preview.statements, Vec::<String>::new());
    database.drop().await;
}

#[tokio::test]
async fn creates_a_table() {
    let setup = "CREATE SCHEMA other; CREATE TABLE other.place (id int PRIMARY KEY);
        CREATE TYPE \"Trạng thái\" AS ENUM ('mới', 'cũ')";
    let Some(database) = Database::create("ig_test_create", setup).await else {
        return;
    };
    let name = r#"Đơn "hàng" 'x'"#;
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
                ..column(r#"Tên "lạ""#, "varchar(50)")
            },
            ColumnDraft {
                default: expression("now()"),
                ..column("select", "timestamptz(3)")
            },
            ColumnDraft {
                default: value("mới"),
                ..column("state", "\"Trạng thái\"")
            },
            ColumnDraft {
                default: value("1.50"),
                ..column("price", "numeric(10,2)")
            },
            column("tags", "text[]"),
            column("data", "jsonb"),
            column("place_id", "int"),
            column("parent_id", "int8"),
        ],
        indexes: vec![
            IndexDraft {
                primary: true,
                ..index(None, &["id"], true)
            },
            index(Some("giá"), &["price", "select"], false),
            index(None, &[r#"Tên "lạ""#], true),
        ],
        foreign_keys: vec![
            ForeignKeyDraft {
                on_delete: "SET NULL".to_owned(),
                ..foreign_key(&["place_id"], "other", "place", &["id"])
            },
            ForeignKeyDraft {
                name: Some("cha".to_owned()),
                ..foreign_key(&["parent_id"], "public", name, &["id"])
            },
        ],
    };

    database.apply("public", None, &draft).await.unwrap();

    let structure = database.structure("public", name).await;
    assert_eq!(structure.kind, TableKind::Table);
    assert_eq!(structure.comment, draft.comment);
    let columns: Vec<_> = structure
        .columns
        .iter()
        .map(|column| {
            (
                column.column.name.as_str(),
                column.column.type_name.as_str(),
                column.column.nullable,
                column.default.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        columns,
        [
            ("id", "bigint", false, None),
            (
                r#"Tên "lạ""#,
                "character varying(50)",
                false,
                Some(r"'it''s \ ok'::character varying")
            ),
            ("select", "timestamp(3) with time zone", true, Some("now()")),
            (
                "state",
                "\"Trạng thái\"",
                true,
                Some("'mới'::public.\"Trạng thái\"")
            ),
            ("price", "numeric(10,2)", true, Some("1.50")),
            ("tags", "text[]", true, None),
            ("data", "jsonb", true, None),
            ("place_id", "integer", true, None),
            ("parent_id", "bigint", true, None),
        ]
    );
    assert_eq!(structure.columns[0].identity, Some(Identity::ByDefault));
    assert_eq!(structure.columns[1].column.comment.as_deref(), Some("Tên"));
    let indexes: Vec<_> = structure
        .indexes
        .iter()
        .map(|index| (index.columns.len(), index.unique, index.primary))
        .collect();
    assert_eq!(
        indexes,
        [(1, true, true), (2, false, false), (1, true, false)]
    );
    let keys: Vec<_> = structure
        .foreign_keys
        .iter()
        .map(|key| (key.referenced_table.as_str(), key.on_delete.as_str()))
        .collect();
    assert_eq!(keys, [(name, "NO ACTION"), ("place", "SET NULL")]);

    let draft = draft_of(name, structure);
    let preview = database
        .preview("public", Some(name), &draft)
        .await
        .unwrap();
    assert_eq!(preview.statements, Vec::<String>::new());
    let error = database
        .preview(
            "public",
            None,
            &TableDraft {
                indexes: vec![],
                ..draft.clone()
            },
        )
        .await;
    assert_eq!(error.unwrap_err().code, ErrorCode::TableExists);
    database.drop().await;
}

#[tokio::test]
async fn changes_columns_indexes_and_foreign_keys() {
    let setup = "CREATE TABLE place (id int PRIMARY KEY, code text UNIQUE);
        INSERT INTO place VALUES (7, 'x');
        CREATE TABLE t (
            id int NOT NULL, old_name text COLLATE \"C\", note varchar(10) DEFAULT 'x', place_id int, gone int,
            CONSTRAINT t_place FOREIGN KEY (place_id) REFERENCES place DEFERRABLE,
            CONSTRAINT t_note UNIQUE (note)
        );
        CREATE INDEX t_partial ON t (old_name) WHERE id > 0;
        COMMENT ON INDEX t_partial IS 'Chú';
        INSERT INTO t VALUES (41, 'a', 'b', 7, 1)";
    let Some(database) = Database::create("ig_test_change", setup).await else {
        return;
    };
    let mut draft = database.draft("public", "t").await;
    draft.name = "renamed".to_owned();
    draft.comment = Some("Bảng".to_owned());
    draft.columns.retain(|column| column.name != "gone");
    find(&mut draft, "id").identity = true;
    let renamed = find(&mut draft, "old_name");
    renamed.name = "new_name".to_owned();
    renamed.type_name = "varchar(30)".to_owned();
    renamed.nullable = false;
    renamed.default = value("d");
    renamed.comment = Some("Cột".to_owned());
    find(&mut draft, "note").default = DefaultDraft::None;
    draft.columns.push(ColumnDraft {
        nullable: false,
        default: value("3"),
        comment: Some("Mới".to_owned()),
        ..column("added", "int")
    });
    for part in &mut draft.indexes {
        match part.name.as_deref() {
            Some("t_partial") => part.columns = vec!["new_name".to_owned(), "id".to_owned()],
            _ => part.name = Some("renamed_note".to_owned()),
        }
    }
    draft.indexes.push(IndexDraft {
        primary: true,
        ..index(None, &["id"], true)
    });
    draft.foreign_keys[0].on_delete = "CASCADE".to_owned();

    let preview = database.preview("public", Some("t"), &draft).await.unwrap();
    assert!(preview.destructive);
    assert_eq!(database.structure("public", "t").await.columns.len(), 5);
    let statements = database.apply("public", Some("t"), &draft).await.unwrap();

    assert_eq!(
        statements,
        [
            r#"ALTER TABLE public.t RENAME TO "renamed";"#,
            r#"ALTER TABLE "public"."renamed" DROP CONSTRAINT "t_place";"#,
            r#"DROP INDEX "public"."t_partial";"#,
            r#"ALTER TABLE "public"."renamed" DROP COLUMN "gone";"#,
            r#"ALTER TABLE "public"."renamed" RENAME COLUMN "old_name" TO "new_name";"#,
            r#"ALTER INDEX "public"."t_note" RENAME TO "renamed_note";"#,
            r#"ALTER TABLE "public"."renamed" ALTER COLUMN "id" ADD GENERATED BY DEFAULT AS IDENTITY;"#,
            r#"SELECT setval(pg_get_serial_sequence('"public"."renamed"', 'id'), GREATEST(max("id"), 0) + 1, false) FROM "public"."renamed";"#,
            r#"ALTER TABLE "public"."renamed" ALTER COLUMN "new_name" TYPE character varying(30) COLLATE pg_catalog."C";"#,
            r#"ALTER TABLE "public"."renamed" ALTER COLUMN "new_name" SET NOT NULL;"#,
            r#"ALTER TABLE "public"."renamed" ALTER COLUMN "new_name" SET DEFAULT 'd';"#,
            r#"ALTER TABLE "public"."renamed" ALTER COLUMN "note" DROP DEFAULT;"#,
            r#"ALTER TABLE "public"."renamed" ADD COLUMN "added" integer DEFAULT '3' NOT NULL;"#,
            r#"CREATE INDEX "t_partial" ON "public"."renamed" USING btree ("new_name", "id") WHERE (id > 0);"#,
            r#"COMMENT ON INDEX "public"."t_partial" IS 'Chú';"#,
            r#"ALTER TABLE "public"."renamed" ADD PRIMARY KEY ("id");"#,
            r#"ALTER TABLE "public"."renamed" ADD CONSTRAINT "t_place" FOREIGN KEY ("place_id") REFERENCES "public"."place" ("id") ON DELETE CASCADE DEFERRABLE;"#,
            r#"COMMENT ON TABLE "public"."renamed" IS 'Bảng';"#,
            r#"COMMENT ON COLUMN "public"."renamed"."new_name" IS 'Cột';"#,
            r#"COMMENT ON COLUMN "public"."renamed"."added" IS 'Mới';"#,
        ]
    );
    let row = database
        .client
        .query_one(
            "INSERT INTO renamed (note, place_id) VALUES ('n', 7) RETURNING id, new_name, added",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(
        (
            row.get::<_, i32>(0),
            row.get::<_, &str>(1),
            row.get::<_, i32>(2)
        ),
        (42, "d", 3)
    );
    let mut draft = database.draft("public", "renamed").await;
    assert_eq!(draft.indexes.len(), 3);
    let preview = database
        .preview("public", Some("renamed"), &draft)
        .await
        .unwrap();
    assert_eq!(preview.statements, Vec::<String>::new());

    find(&mut draft, "id").identity = false;
    find(&mut draft, "new_name").nullable = true;
    find(&mut draft, "new_name").comment = None;
    draft.comment = Some(String::new());
    draft.indexes.clear();
    draft.foreign_keys.clear();
    database
        .apply("public", Some("renamed"), &draft)
        .await
        .unwrap();
    let structure = database.structure("public", "renamed").await;
    assert_eq!(structure.columns[0].identity, None);
    assert!(structure.columns[1].column.nullable);
    assert_eq!(
        (
            structure.columns[1].column.comment.clone(),
            structure.comment
        ),
        (None, None)
    );
    assert!(structure.indexes.is_empty() && structure.foreign_keys.is_empty());
    database.drop().await;
}

#[tokio::test]
async fn swaps_the_names_of_two_columns() {
    let setup = "CREATE TABLE t (a int, b text, CONSTRAINT positive CHECK (a > 0));
        CREATE INDEX on_a ON t (a); INSERT INTO t VALUES (1, 'one')";
    let Some(database) = Database::create("ig_test_swap", setup).await else {
        return;
    };
    let mut draft = database.draft("public", "t").await;
    draft.columns[0].name = "b".to_owned();
    draft.columns[1].name = "a".to_owned();
    draft.indexes[0].columns = vec!["b".to_owned()];

    let statements = database.apply("public", Some("t"), &draft).await.unwrap();

    assert_eq!(statements.len(), 3, "{statements:?}");
    let row = database
        .client
        .query_one("SELECT a, b FROM t", &[])
        .await
        .unwrap();
    assert_eq!((row.get::<_, &str>(0), row.get::<_, i32>(1)), ("one", 1));
    let structure = database.structure("public", "t").await;
    assert_eq!(structure.indexes[0].columns, ["b"]);
    assert_eq!(structure.checks[0].definition, "CHECK ((b > 0))");
    database.drop().await;
}

#[tokio::test]
async fn renames_a_table_that_references_itself() {
    let setup = "CREATE TABLE t (id int PRIMARY KEY, parent_id int REFERENCES t)";
    let Some(database) = Database::create("ig_test_self", setup).await else {
        return;
    };
    let mut draft = database.draft("public", "t").await;
    draft.name = "tree".to_owned();
    for table in ["t", "tree"] {
        draft.foreign_keys[0].referenced_table = table.to_owned();
        let preview = database.preview("public", Some("t"), &draft).await.unwrap();
        assert_eq!(
            preview.statements,
            ["ALTER TABLE public.t RENAME TO \"tree\";"]
        );
    }
    draft.columns[0].name = "key".to_owned();
    draft.foreign_keys[0].on_delete = "CASCADE".to_owned();

    database.apply("public", Some("t"), &draft).await.unwrap();

    let structure = database.structure("public", "tree").await;
    assert_eq!(structure.foreign_keys[0].referenced_table, "tree");
    assert_eq!(structure.foreign_keys[0].referenced_columns, ["key"]);
    assert_eq!(structure.foreign_keys[0].on_delete, "CASCADE");
    database.drop().await;
}

#[tokio::test]
async fn converts_types_and_warns_about_lost_values() {
    let setup = "CREATE TYPE state AS ENUM ('on', 'off');
        CREATE TABLE t (
            small int, wide bigint, words varchar(5), long text, flag text DEFAULT 'on', price numeric(10, 2),
            list int[], moment timestamptz, on_off state
        );
        INSERT INTO t VALUES (1, 2, 'abc', 'abcdefgh', 'off', 1.25, '{1,2}', '2026-01-02 03:04:05+00', 'on')";
    let Some(database) = Database::create("ig_test_types", setup).await else {
        return;
    };
    let cases = [
        ("small", "bigint", "", false),
        ("wide", "integer", "", true),
        ("wide", "double precision", "", true),
        ("small", "double precision", "", false),
        ("small", "text", "", false),
        ("small", "boolean", r#" USING "small"::boolean"#, true),
        ("words", "character varying(9)", "", false),
        ("words", "text", "", false),
        ("words", "character varying(3)", "", true),
        ("price", "numeric(12,2)", "", false),
        ("price", "numeric(12,1)", "", true),
        ("list", "bigint[]", r#" USING "list"::text::bigint[]"#, true),
        ("moment", "date", "", true),
        ("on_off", "text", "", false),
    ];
    for (name, type_name, using, destructive) in cases {
        let mut draft = database.draft("public", "t").await;
        find(&mut draft, name).type_name = type_name.to_owned();
        let preview = database.preview("public", Some("t"), &draft).await.unwrap();
        let expected =
            format!(r#"ALTER TABLE "public"."t" ALTER COLUMN "{name}" TYPE {type_name}{using};"#);
        assert_eq!(preview.statements, [expected]);
        assert_eq!(preview.destructive, destructive, "{name} {type_name}");
    }

    let mut draft = database.draft("public", "t").await;
    find(&mut draft, "small").type_name = "boolean".to_owned();
    find(&mut draft, "list").type_name = "bigint[]".to_owned();
    let flag = find(&mut draft, "flag");
    flag.type_name = "state".to_owned();
    flag.default = value("on");
    database.apply("public", Some("t"), &draft).await.unwrap();
    let query = "SELECT concat_ws('|', small, list, flag) FROM t";
    let row = database.client.query_one(query, &[]).await.unwrap();
    assert_eq!(row.get::<_, &str>(0), "t|{1,2}|off");
    let structure = database.structure("public", "t").await;
    assert_eq!(
        structure.columns[4].default.as_deref(),
        Some("'on'::public.state")
    );

    let mut draft = database.draft("public", "t").await;
    find(&mut draft, "long").type_name = "varchar(4)".to_owned();
    let error = database
        .apply("public", Some("t"), &draft)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::QueryFailed);
    assert_eq!(
        error.message.as_deref(),
        Some("value too long for type character varying(4)")
    );
    let mut draft = database.draft("public", "t").await;
    find(&mut draft, "words").type_name = "int".to_owned();
    let error = database
        .apply("public", Some("t"), &draft)
        .await
        .unwrap_err();
    assert!(
        error
            .message
            .unwrap()
            .contains("invalid input syntax for type integer")
    );
    database.drop().await;
}

#[tokio::test]
async fn keeps_what_the_draft_does_not_describe() {
    let Some(database) = Database::create("ig_test_kept", SHOP).await else {
        return;
    };
    let table = "order \"item\"";
    let reader = "DROP VIEW item_view; DROP ROLE IF EXISTS ig_test_kept; CREATE ROLE ig_test_kept;
        GRANT SELECT ON \"Bán hàng\".\"order \"\"item\"\"\" TO ig_test_kept";
    database.client.batch_execute(reader).await.unwrap();
    let before = database.structure("Bán hàng", table).await;
    let mut draft = database.draft("Bán hàng", table).await;
    find(&mut draft, "code").type_name = "varchar(40)".to_owned();
    find(&mut draft, "line").nullable = false;
    find(&mut draft, "customer_code").name = "mã khách".to_owned();
    draft.comment = None;

    database
        .apply("Bán hàng", Some(table), &draft)
        .await
        .unwrap();

    let after = database.structure("Bán hàng", table).await;
    assert_eq!(after.checks, before.checks);
    assert_eq!(after.triggers, before.triggers);
    let names = |structure: &Structure| -> Vec<_> {
        structure
            .indexes
            .iter()
            .map(|index| index.name.clone())
            .collect()
    };
    assert_eq!(names(&after), names(&before));
    let code = after
        .columns
        .iter()
        .find(|c| c.column.name == "code")
        .unwrap();
    assert_eq!(code.collation.as_deref(), Some("C"));
    let total = after
        .columns
        .iter()
        .find(|c| c.column.name == "total")
        .unwrap();
    assert!(total.column.generated);
    assert_eq!(
        after.foreign_keys[0].columns,
        ["customer_region", "mã khách"]
    );
    let query = "SELECT has_table_privilege('ig_test_kept', $1, 'SELECT')";
    let path = "\"Bán hàng\".\"order \"\"item\"\"\"";
    let row = database.client.query_one(query, &[&path]).await.unwrap();
    assert!(row.get::<_, bool>(0));

    let mut draft = database.draft("Bán hàng", table).await;
    let mut indexes = draft.indexes.iter_mut();
    let expression = indexes
        .find(|i| i.name.as_deref() == Some("item_expression"))
        .unwrap();
    expression.columns = vec!["qty".to_owned()];
    let error = database
        .preview("Bán hàng", Some(table), &draft)
        .await
        .unwrap_err();
    assert!(error.message.unwrap().contains("item_expression"));
    database.drop().await;
}

#[tokio::test]
async fn undoes_everything_when_a_statement_fails() {
    let setup = "CREATE TABLE t (id int, note text); INSERT INTO t VALUES (1, NULL)";
    let Some(database) = Database::create("ig_test_undo", setup).await else {
        return;
    };
    let before = database.structure("public", "t").await;
    let mut draft = database.draft("public", "t").await;
    draft.name = "other".to_owned();
    find(&mut draft, "id").name = "key".to_owned();
    find(&mut draft, "note").nullable = false;

    let error = database
        .apply("public", Some("t"), &draft)
        .await
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::QueryFailed);
    assert!(error.message.unwrap().contains("contains null values"));
    assert_eq!(database.structure("public", "t").await, before);
    database.drop().await;
}

#[tokio::test]
async fn refuses_a_table_that_changed_since_the_preview() {
    let setup = "CREATE TABLE t (id int, note text); INSERT INTO t VALUES (1, 'a')";
    let Some(database) = Database::create("ig_test_stale", setup).await else {
        return;
    };
    let mut draft = database.draft("public", "t").await;
    find(&mut draft, "note").name = "text".to_owned();
    let preview = database.preview("public", Some("t"), &draft).await;
    let expected = preview.unwrap().statements;
    let other = &database.client;
    other
        .batch_execute("BEGIN; ALTER TABLE t ADD COLUMN precious int DEFAULT 7")
        .await
        .unwrap();

    let apply = database.apply_expected("public", Some("t"), &draft, &expected);
    let commit = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        other.batch_execute("COMMIT").await.unwrap();
    };
    let (applied, ()) = tokio::join!(apply, commit);

    assert_eq!(applied.unwrap_err().code, ErrorCode::TableChanged);
    let row = other
        .query_one("SELECT precious, note FROM t", &[])
        .await
        .unwrap();
    assert_eq!((row.get::<_, i32>(0), row.get::<_, &str>(1)), (7, "a"));

    let mut draft = database.draft("public", "t").await;
    find(&mut draft, "note").nullable = false;
    let preview = database.preview("public", Some("t"), &draft).await;
    let expected = preview.unwrap().statements;
    other
        .batch_execute("ALTER TABLE t DROP COLUMN note")
        .await
        .unwrap();
    let applied = database
        .apply_expected("public", Some("t"), &draft, &expected)
        .await;
    assert_eq!(applied.unwrap_err().code, ErrorCode::TableChanged);

    let mut new = draft_of("new", database.structure("public", "t").await);
    for column in &mut new.columns {
        column.original_name = None;
    }
    let applied = database
        .apply_expected("public", None, &new, &expected)
        .await;
    assert_eq!(applied.unwrap_err().code, ErrorCode::TableChanged);
    let tables = database
        .driver
        .tables(database.name, "public")
        .await
        .unwrap();
    assert_eq!(tables.len(), 1);
    database.drop().await;
}

#[tokio::test]
async fn runs_nothing_but_the_wanted_change() {
    let setup = "CREATE TABLE t (id int); CREATE TABLE victim (id int)";
    let Some(database) = Database::create("ig_test_inject", setup).await else {
        return;
    };
    let types = [
        "int; DROP TABLE victim",
        "int, DROP COLUMN id",
        "int); DROP TABLE victim; --",
        "int DEFAULT 1",
        "int USING (SELECT 1)",
        "int /*",
        "",
        "serial",
        "missing",
        "SETOF int",
    ];
    for type_name in types {
        let mut draft = database.draft("public", "t").await;
        draft.columns.push(column("added", type_name));
        for table in [Some("t"), None] {
            if table.is_none() {
                draft.name = "created".to_owned();
                draft.columns = vec![column("added", type_name)];
            }
            let error = database.preview("public", table, &draft).await.unwrap_err();
            assert_eq!(error.code, ErrorCode::QueryFailed, "{type_name}");
            assert!(error.message.is_some(), "{type_name}");
        }
    }

    let mut draft = database.draft("public", "t").await;
    draft.columns.push(ColumnDraft {
        default: expression("1; DROP TABLE victim"),
        ..column("added", "int")
    });
    let error = database
        .apply("public", Some("t"), &draft)
        .await
        .unwrap_err();
    assert!(error.message.unwrap().contains("multiple commands"));

    let mut draft = database.draft("public", "t").await;
    draft.comment = Some("'; DROP TABLE victim; --".to_owned());
    draft.columns.push(ColumnDraft {
        default: value("'); DROP TABLE victim; --"),
        comment: Some("\\'; DROP TABLE victim; --".to_owned()),
        ..column("x\" int; DROP TABLE victim; --", "text")
    });
    database.apply("public", Some("t"), &draft).await.unwrap();
    let structure = database.structure("public", "t").await;
    assert_eq!(structure.columns[1].column.name, draft.columns[1].name);
    assert_eq!(
        structure.columns[1].column.comment,
        draft.columns[1].comment
    );
    assert_eq!(structure.comment, draft.comment);
    let tables = database
        .driver
        .tables(database.name, "public")
        .await
        .unwrap();
    assert_eq!(tables.len(), 2);

    let mut wrong = database.draft("public", "t").await;
    wrong.columns[0].original_name = Some("missing".to_owned());
    let error = database
        .preview("public", Some("t"), &wrong)
        .await
        .unwrap_err();
    assert_eq!(
        error.message.as_deref(),
        Some("column \"missing\" does not exist")
    );
    let missing = database
        .preview("public", Some("missing"), &draft)
        .await
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::TableNotFound);
    let mut taken = database.draft("public", "t").await;
    taken.name = "victim".to_owned();
    let error = database
        .preview("public", Some("t"), &taken)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::TableExists);
    database.drop().await;
}

#[tokio::test]
async fn moves_tables_and_manages_schemas() {
    let setup = "CREATE TABLE a (id serial PRIMARY KEY); CREATE TABLE b (a_id int REFERENCES a);
        CREATE VIEW v AS SELECT * FROM a; CREATE SCHEMA full_one; CREATE TABLE full_one.b ()";
    let Some(database) = Database::create("ig_test_move", setup).await else {
        return;
    };
    let (driver, name) = (&database.driver, database.name);
    let schema = "Kho \"mới\"";
    let request = |tables: &[&str], to: &str| TableMove {
        tables: tables.iter().map(|&table| table.to_owned()).collect(),
        to_schema: to.to_owned(),
    };

    driver.create_schema(name, schema).await.unwrap();
    let again = driver.create_schema(name, schema).await.unwrap_err();
    assert_eq!(again.code, ErrorCode::QueryFailed);
    driver
        .move_tables(name, "public", &request(&["a", "v"], schema))
        .await
        .unwrap();
    let moved = driver.tables(name, schema).await.unwrap();
    assert_eq!(moved.len(), 2);
    let error = driver
        .move_tables(name, schema, &request(&["a", "missing"], "public"))
        .await;
    assert_eq!(error.unwrap_err().code, ErrorCode::TableNotFound);
    assert_eq!(driver.tables(name, schema).await.unwrap().len(), 2);
    let error = driver
        .move_tables(name, "public", &request(&["b"], "full_one"))
        .await;
    assert_eq!(error.unwrap_err().code, ErrorCode::TableExists);
    let error = driver
        .move_tables(name, "public", &request(&["b"], "missing"))
        .await;
    assert_eq!(error.unwrap_err().code, ErrorCode::QueryFailed);

    let refused = driver.drop_schema(name, schema, false).await.unwrap_err();
    assert!(refused.message.unwrap().contains("depends on"));
    driver.drop_schema(name, schema, true).await.unwrap();
    let schemas = driver.schemas(name).await.unwrap();
    assert!(schemas.iter().all(|found| found.name != schema));
    assert!(
        database
            .structure("public", "b")
            .await
            .foreign_keys
            .is_empty()
    );
    database.drop().await;
}

#[tokio::test]
async fn reports_a_missing_privilege() {
    let setup = "CREATE TABLE t (id int); CREATE SCHEMA other";
    let Some(database) = Database::create("ig_test_denied", setup).await else {
        return;
    };
    let mut login = database.server.login(Some(database.name));
    let role = format!(
        "DROP ROLE IF EXISTS ig_test_denied; CREATE ROLE ig_test_denied LOGIN PASSWORD '{}'",
        login.password
    );
    database.client.batch_execute(&role).await.unwrap();
    login.username = "ig_test_denied".to_owned();
    let session = support::open(login).await.unwrap();
    let driver = session.driver.sql().unwrap();
    let mut draft = database.draft("public", "t").await;
    draft.columns.push(column("added", "int"));
    let name = database.name;

    let changed = change(Some("t"), &draft);
    let preview = driver
        .preview_table_change(name, "public", &changed)
        .await
        .unwrap();
    assert_eq!(preview.statements.len(), 1);
    let agreed = approved(Some("t"), &draft, &preview.statements);
    let request = TableMove {
        tables: vec!["t".to_owned()],
        to_schema: "other".to_owned(),
    };
    let errors = [
        driver
            .apply_table_change(name, "public", &agreed)
            .await
            .unwrap_err(),
        driver
            .move_tables(name, "public", &request)
            .await
            .unwrap_err(),
        driver.create_schema(name, "mine").await.unwrap_err(),
        driver.drop_schema(name, "other", true).await.unwrap_err(),
    ];
    for error in errors {
        assert_eq!(error.code, ErrorCode::QueryFailed);
        let message = error.message.unwrap();
        assert!(
            message.contains("must be owner") || message.contains("denied"),
            "{message}"
        );
    }
    database.drop().await;
}

#[tokio::test]
async fn lists_types_and_default_functions() {
    let Some(database) = Database::create("ig_test_type_list", SHOP).await else {
        return;
    };
    let setup =
        "CREATE FUNCTION tools.next_code() RETURNS text LANGUAGE sql AS 'SELECT ''x''::text'";
    database.client.batch_execute(setup).await.unwrap();

    let types = database.driver.column_types(database.name).await.unwrap();

    let custom = types.groups.last().unwrap();
    assert_eq!(custom.name, "custom");
    assert_eq!(
        custom.types,
        [
            "\"Trạng thái\"",
            "tools.address",
            "tools.amount",
            "tools.price_range"
        ]
    );
    assert!(types.default_functions.contains(&"now()".to_owned()));
    assert!(
        types
            .default_functions
            .contains(&"tools.next_code()".to_owned())
    );
    for group in &types.groups {
        for name in &group.types {
            let draft = TableDraft {
                name: "probe".to_owned(),
                comment: None,
                columns: vec![column("c", name)],
                indexes: Vec::new(),
                foreign_keys: Vec::new(),
            };
            let preview = database.preview("public", None, &draft).await.unwrap();
            assert!(
                preview.statements[0].contains(&format!("\"c\" {name}")),
                "{name}"
            );
        }
    }
    database.drop().await;
}
