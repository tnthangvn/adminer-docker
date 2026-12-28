use std::collections::{BTreeSet, HashMap};

use ig_core::{AppError, ErrorCode, ExportScope, LeftOut};
use tokio_postgres::types::Type;

use super::{
    LARGE_OBJECTS,
    catalog::{Catalog, Extra, Inherited, Name, Params, QUALIFY_NAMES, read_extras, select},
    write::{Item, Packer, Section, Start, integer, start_block, write_item, write_start},
};
use crate::{
    postgres::{
        contents::{self, Content, Links, Part, Reach},
        ddl::{self, Check, Column, Dependency, Relation},
        export::{Member, copied_columns, next_row, sequence_positions, start_copy_out},
        session::Session,
        structure::{Node, PG_CLASS},
    },
    transfer::Output,
};

const PG_LARGEOBJECT: u32 = 2613;
const PG_DATABASE: u32 = 1262;
const ROWS_BLOCK: u8 = 1;
const LARGE_OBJECTS_BLOCK: u8 = 3;
const LARGE_OBJECT_PART: i32 = 1024 * 1024;
const USUAL_ACCESS_METHOD: &str = "heap";
const END_OF_ROWS: &[u8] = b"\\.\n\n\n";
const START: &str = "\
SELECT current_database()::text, current_setting('server_version'), ARRAY[
    date_part('year', localtimestamp), date_part('month', localtimestamp),
    date_part('day', localtimestamp), date_part('hour', localtimestamp),
    date_part('minute', localtimestamp), floor(date_part('second', localtimestamp))
]::integer[]";

const DATABASE: &str = "\
SELECT oid, format('CREATE DATABASE %I WITH TEMPLATE = template0 ENCODING = %L%s;', datname,
    pg_encoding_to_char(encoding), concat(
        ' LC_COLLATE = ' || quote_literal(datcollate), ' LC_CTYPE = ' || quote_literal(datctype),
        CASE WHEN f.fields ->> 'datlocprovider' = 'i' THEN ' LOCALE_PROVIDER = icu ICU_LOCALE = '
            || quote_literal(COALESCE(f.fields ->> 'datlocale', f.fields ->> 'daticulocale')) END,
        CASE WHEN f.fields ->> 'datlocprovider' = 'b'
            THEN ' LOCALE_PROVIDER = builtin BUILTIN_LOCALE = '
            || quote_literal(f.fields ->> 'datlocale') END
    )), format('DROP DATABASE %I;', datname), datname::text
FROM pg_database d
CROSS JOIN LATERAL (SELECT to_jsonb(d) AS fields) f
WHERE datname = current_database()";

const EVENT_TRIGGERS: &str = "\
SELECT 'pg_event_trigger'::regclass::oid, e.oid, e.evtname::text, concat(
    format('CREATE EVENT TRIGGER %I ON %I', e.evtname, e.evtevent),
    E'\n    WHEN TAG IN (' || (
        SELECT string_agg(quote_literal(t.tag), ', ') FROM unnest(e.evttags) t (tag)
    ) || ')',
    format(E'\n    EXECUTE FUNCTION %s();', e.evtfoid::regproc),
    CASE e.evtenabled
        WHEN 'D' THEN format(E'\n\nALTER EVENT TRIGGER %I DISABLE;', e.evtname)
        WHEN 'R' THEN format(E'\n\nALTER EVENT TRIGGER %I ENABLE REPLICA;', e.evtname)
        WHEN 'A' THEN format(E'\n\nALTER EVENT TRIGGER %I ENABLE ALWAYS;', e.evtname)
    END
), format('DROP EVENT TRIGGER %I;', e.evtname)
FROM pg_event_trigger e
WHERE NOT EXISTS (
    SELECT FROM pg_depend d
    WHERE d.classid = 'pg_event_trigger'::regclass AND d.objid = e.oid AND d.deptype = 'e'
)
ORDER BY e.evtname";

const EXTENSION_TABLES: &str = "\
SELECT c.oid, n.nspname, c.relname, format('%I.%I', n.nspname, c.relname), u.condition, c.relkind
FROM pg_extension x
CROSS JOIN LATERAL unnest(x.extconfig, x.extcondition) u (id, condition)
JOIN pg_class c ON c.oid = u.id AND c.relkind IN ('r', 'p', 'S')
JOIN pg_namespace n ON n.oid = c.relnamespace
ORDER BY n.nspname, c.relname";

const COUNT_LARGE_OBJECTS: &str = "\
SELECT count(*), count(d.objoid)
FROM pg_largeobject_metadata m
LEFT JOIN pg_description d ON d.classoid = 'pg_largeobject'::regclass AND d.objoid = m.oid";

const NEXT_LARGE_OBJECTS: &str = "\
SELECT m.oid, quote_literal(d.description)
FROM pg_largeobject_metadata m
LEFT JOIN pg_description d ON d.classoid = 'pg_largeobject'::regclass AND d.objoid = m.oid
WHERE m.oid > $1
ORDER BY m.oid
LIMIT 1000";

const READ_LARGE_OBJECT: &str = "SELECT pg_catalog.lo_get($1, $2, $3)";

struct Table {
    id: u32,
    oid: u32,
    schema: Option<String>,
    name: String,
    keys: Vec<Check>,
    comments: Vec<String>,
    relation: Relation,
}

#[derive(Default)]
struct Archive {
    items: Vec<Item>,
    ids: HashMap<Node, u32>,
    schemas: HashMap<String, u32>,
    keys: HashMap<u32, Vec<u32>>,
    keys_of_partitions: HashMap<String, Vec<u32>>,
    rows: Vec<(u32, String)>,
}

struct LargeObjects {
    count: i64,
    comments: i64,
}

pub async fn left_out(
    session: &Session,
    scope: &ExportScope,
    reach: &Reach<'_>,
    members: &[Member],
) -> Result<LeftOut, AppError> {
    let written = members.iter().filter(|member| member.has_structure);
    let oids: Vec<_> = written.map(|member| member.oid).collect();
    let extras = read_extras(session, &oids).await?;
    let nodes: Vec<_> = extras.iter().map(|extra| extra.node).collect();
    let objects = contents::left_out_of_archive(session, reach, members, &nodes).await?;
    let large_objects = if scope.whole_database {
        0
    } else {
        count_large_objects(session).await?.count
    };
    Ok(LeftOut {
        objects,
        large_objects: large_objects.unsigned_abs(),
    })
}

pub async fn write(
    session: &Session,
    reach: &Reach<'_>,
    members: &[Member],
    filters: &str,
    output: &mut Output<'_>,
) -> Result<(), AppError> {
    let is_database = matches!(reach, Reach::Database);
    let contents = contents::read(session, reach, members).await?;
    session.run(QUALIFY_NAMES).await?;
    let nodes: Vec<_> = contents.parts.iter().map(|part| part.node).collect();
    let relations = nodes.iter().filter(|node| node.0 == PG_CLASS);
    let relations: Vec<_> = relations.map(|node| node.1).collect();
    let catalog = Catalog::read(session, contents.links, &nodes, &relations).await?;
    let extras = read_extras(session, &relations).await?;

    let mut archive = Archive::default();
    archive.add_settings();
    if is_database {
        archive.add_database(session).await?;
    }
    for schema in &contents.schemas {
        archive.add_schema(schema);
    }
    let (tables, checks) = archive.add_parts(contents.parts, &catalog);
    let first_late = archive.items.len();
    archive.add_rows(session, members, filters).await?;
    let mut sequences: Vec<_> = match reach {
        Reach::Tables => Vec::new(),
        _ => relations_of_sequences(&archive.ids, &catalog),
    };
    if is_database {
        sequences.extend(archive.add_rows_of_extensions(session).await?);
    }
    archive.add_positions(session, members, &sequences).await?;
    let large_objects = if is_database {
        count_large_objects(session).await?
    } else {
        LargeObjects {
            count: 0,
            comments: 0,
        }
    };
    let large_objects_id = (large_objects.count > 0).then(|| {
        archive.add(Item {
            has_data: true,
            ..Item::new(LARGE_OBJECTS, LARGE_OBJECTS, Section::Data)
        })
    });
    archive.add_keys(&tables);
    archive.add_extras(&extras);
    archive.add_triggers(&tables);
    for table in &tables {
        archive.add_foreign_keys(table, &catalog);
    }
    let checks = checks.into_iter().map(|(domain, check)| {
        let Item { schema, tag, .. } = &archive.items[domain as usize - 1];
        archive.add(Item {
            schema: schema.clone(),
            needs: vec![domain],
            definition: check,
            ..Item::new("CHECK CONSTRAINT", tag.clone(), Section::PostData)
        })
    });
    let checks: Vec<_> = checks.collect();
    archive.add_comments(contents.comments, &checks);
    let extra_nodes: Vec<_> = extras.iter().map(|extra| extra.node).collect();
    let extra_ids: Vec<_> = extra_nodes
        .iter()
        .filter_map(|node| archive.ids.get(node).copied())
        .collect();
    archive.add_comments(contents::comments(session, &extra_nodes).await?, &extra_ids);
    archive.add_refreshes(&tables, &catalog);
    if is_database {
        archive.add_event_triggers(session).await?;
    }
    archive
        .write(
            session,
            first_late,
            &large_objects,
            large_objects_id,
            output,
        )
        .await
}

fn relations_of_sequences(ids: &HashMap<Node, u32>, catalog: &Catalog) -> Vec<u32> {
    let is_sequence = |node: &&Node| {
        catalog
            .names
            .get(node)
            .is_some_and(|name| name.kind == "SEQUENCE")
    };
    ids.keys().filter(is_sequence).map(|node| node.1).collect()
}

impl Table {
    fn item(&self, kind: &str, tag: &str) -> Item {
        Item {
            schema: self.schema.clone(),
            needs: vec![self.id],
            ..Item::new(kind, tag, Section::PostData)
        }
    }

    fn sub_item(&self, kind: &str, identifier: &str) -> Item {
        self.item(kind, &format!("{} {}", self.name, unquoted(identifier)))
    }

    fn is_partition(&self) -> bool {
        let mut parents = self.relation.parents.iter();
        parents.any(|parent| parent.bound.is_some())
    }
}

impl Archive {
    fn add(&mut self, item: Item) -> u32 {
        let id = self.items.len() as u32 + 1;
        if item.node.0 != 0 {
            self.ids.insert(item.node, id);
        }
        self.items.push(item);
        id
    }

    fn add_key(&mut self, table: &Table, mut item: Item) {
        let path = &table.relation.identifier;
        let of_partitions = self.keys_of_partitions.get(path).into_iter().flatten();
        item.needs.extend(of_partitions);
        let id = self.add(item);
        self.keys.entry(table.oid).or_default().push(id);
        for parent in &table.relation.parents {
            let keys = self.keys_of_partitions.entry(parent.identifier.clone());
            keys.or_default().push(id);
        }
    }

    fn add_settings(&mut self) {
        for (kind, statement) in [
            ("ENCODING", "SET client_encoding = 'UTF8';"),
            ("STDSTRINGS", "SET standard_conforming_strings = 'on';"),
            (
                "SEARCHPATH",
                "SELECT pg_catalog.set_config('search_path', '', false);",
            ),
        ] {
            self.add(Item {
                definition: statement.to_owned(),
                ..Item::new(kind, kind, Section::PreData)
            });
        }
    }

    async fn add_database(&mut self, session: &Session) -> Result<(), AppError> {
        let found = select(session, DATABASE, &[], |row| {
            Ok(Item {
                node: (PG_DATABASE, row.try_get(0)?),
                definition: row.try_get(1)?,
                drop: row.try_get(2)?,
                ..Item::new("DATABASE", row.try_get::<_, String>(3)?, Section::PreData)
            })
        });
        for database in found.await? {
            self.add(database);
        }
        Ok(())
    }

    fn add_schema(&mut self, schema: &str) {
        let id = self.add(Item {
            definition: format!("CREATE SCHEMA {schema};"),
            drop: format!("DROP SCHEMA {schema};"),
            ..Item::new("SCHEMA", unquoted(schema), Section::PreData)
        });
        self.schemas.insert(unquoted(schema), id);
    }

    fn add_parts(
        &mut self,
        parts: Vec<Part>,
        catalog: &Catalog,
    ) -> (Vec<Table>, Vec<(u32, String)>) {
        let mut tables = Vec::new();
        let mut checks = Vec::new();
        let mut owned = Vec::new();
        for part in parts {
            let Some(name) = catalog.names.get(&part.node) else {
                continue;
            };
            let mut item = Item {
                node: part.node,
                schema: name.schema.clone(),
                drop: format!("DROP {} {};", name.kind, name.identity),
                needs: self.needs(part.node, name, &catalog.links),
                ..Item::new(&name.kind, &name.tag, Section::PreData)
            };
            match part.content {
                Content::Object(_, object) => {
                    let mut statements = object.create().into_iter();
                    let create = statements.next().unwrap_or_default();
                    item.definition = match object {
                        Dependency::Extension { .. } => create,
                        Dependency::Sequence { .. } => create.replacen(" IF NOT EXISTS", "", 1),
                        _ => create.replacen("CREATE OR REPLACE ", "CREATE ", 1),
                    };
                    if let Some(own) = object.own() {
                        item.drop.clear();
                        owned.push((part.node, own));
                    }
                    let id = self.add(item);
                    checks.extend(statements.map(|check| (id, check)));
                }
                Content::Aggregate(_, definition) => {
                    item.definition = definition.replacen("CREATE OR REPLACE ", "CREATE ", 1);
                    self.add(item);
                }
                Content::Relation(relation) => {
                    let access_method = name.access_method.clone();
                    item.access_method = access_method.filter(|name| name != USUAL_ACCESS_METHOD);
                    tables.push(self.add_relation(item, *relation, catalog));
                }
            }
        }
        for (node, own) in owned {
            let name = &catalog.names[&node];
            self.add(Item {
                schema: name.schema.clone(),
                needs: vec![self.ids[&node]],
                definition: own,
                ..Item::new("SEQUENCE OWNED BY", &name.tag, Section::PreData)
            });
        }
        for table in &tables {
            for attach in ddl::attach_to_parents(&table.relation) {
                self.add(Item {
                    section: Section::PreData,
                    definition: attach,
                    ..table.item("TABLE ATTACH", &table.name)
                });
            }
        }
        (tables, checks)
    }

    fn needs(&self, node: Node, name: &Name, links: &Links) -> Vec<u32> {
        let schema = name.schema.as_ref();
        let schema = schema.and_then(|schema| self.schemas.get(schema)).copied();
        let targets = links
            .from(node)
            .filter_map(|target| self.ids.get(&target).copied());
        let needs: BTreeSet<_> = targets.chain(schema).collect();
        needs.into_iter().collect()
    }

    fn add_relation(&mut self, mut item: Item, mut relation: Relation, catalog: &Catalog) -> Table {
        let oid = item.node.1;
        let comments = ddl::comments(&relation);
        let mut changes = catalog.settings.get(&oid).cloned().unwrap_or_default();
        if relation.parents.iter().any(|parent| parent.bound.is_none()) {
            let nothing = Inherited::default();
            let inherited = catalog.inherited.get(&oid).unwrap_or(&nothing);
            changes.splice(0..0, inherit(&mut relation, inherited));
        }
        let is_partitioned = relation.partition_key.is_some() || !relation.parents.is_empty();
        let mut keys = Vec::new();
        if !is_partitioned {
            let is_late = |check: &mut Check| {
                let key = (oid, check.identifier.clone());
                !check.definition.starts_with("CHECK ") && !catalog.keys_of_views.contains(&key)
            };
            keys = relation.constraints.extract_if(.., is_late).collect();
        }
        let is_populated = relation.populated;
        relation.populated &= relation.kind != "m";
        let mut statements = ddl::create_relation(&relation);
        relation.populated = is_populated;
        statements.append(&mut changes);
        item.definition = statements.join("\n\n");
        let (schema, name) = (item.schema.clone(), item.tag.clone());
        Table {
            id: self.add(item),
            oid,
            schema,
            name,
            keys,
            comments,
            relation,
        }
    }

    async fn add_rows(
        &mut self,
        session: &Session,
        members: &[Member],
        filters: &str,
    ) -> Result<(), AppError> {
        for member in members.iter().filter(|m| m.has_data && m.kind == b'r') {
            let table = self.ids.get(&(PG_CLASS, member.oid)).copied();
            let path = &member.path;
            let columns = copied_columns(session, member.oid).await?;
            let source = if filters.is_empty() {
                format!("{path}{}", in_brackets(&columns))
            } else {
                format!("(SELECT {columns} FROM ONLY {path}{filters})")
            };
            self.add_table_data(
                Item {
                    schema: Some(member.schema_name.clone()),
                    needs: table.into_iter().collect(),
                    ..Item::new("TABLE DATA", &member.name, Section::Data)
                },
                path,
                &columns,
                &source,
            );
        }
        Ok(())
    }

    fn add_table_data(&mut self, item: Item, path: &str, columns: &str, source: &str) {
        let id = self.add(Item {
            copy: format!("COPY {path}{} FROM stdin;", in_brackets(columns)),
            has_data: true,
            ..item
        });
        self.rows.push((id, format!("COPY {source} TO STDOUT")));
    }

    async fn add_rows_of_extensions(&mut self, session: &Session) -> Result<Vec<u32>, AppError> {
        let found = select(session, EXTENSION_TABLES, &[], |row| {
            let oid: u32 = row.try_get(0)?;
            let [schema, name, path, condition]: [String; 4] = [
                row.try_get(1)?,
                row.try_get(2)?,
                row.try_get(3)?,
                row.try_get(4)?,
            ];
            Ok((oid, schema, name, path, condition, row.try_get::<_, i8>(5)?))
        });
        let mut sequences = Vec::new();
        for (oid, schema, name, path, condition, kind) in found.await? {
            if kind as u8 == b'S' {
                sequences.push(oid);
                continue;
            }
            let columns = copied_columns(session, oid).await?;
            let only = if kind as u8 == b'r' { "ONLY " } else { "" };
            let source = format!("(SELECT {columns} FROM {only}{path} {condition})");
            let item = Item {
                schema: Some(schema),
                ..Item::new("TABLE DATA", name, Section::Data)
            };
            self.add_table_data(item, &path, &columns, &source);
        }
        Ok(sequences)
    }

    async fn add_positions(
        &mut self,
        session: &Session,
        members: &[Member],
        sequences: &[u32],
    ) -> Result<(), AppError> {
        let tables = members.iter().filter(|member| member.has_data);
        let tables: Vec<_> = tables.map(|member| member.oid).collect();
        for position in sequence_positions(session, &tables, sequences).await? {
            let sequence = self.ids.get(&(PG_CLASS, position.oid)).copied();
            self.add(Item {
                schema: Some(position.schema),
                needs: sequence.into_iter().collect(),
                definition: position.statement,
                ..Item::new("SEQUENCE SET", position.name, Section::Data)
            });
        }
        Ok(())
    }

    fn add_keys(&mut self, tables: &[Table]) {
        for table in tables.iter().rev() {
            let path = &table.relation.identifier;
            for key in &table.keys {
                let name = &key.identifier;
                let clause = format!("{name} {}", key.definition);
                let item = Item {
                    definition: format!("ALTER TABLE ONLY {path} ADD CONSTRAINT {clause};"),
                    drop: format!("ALTER TABLE ONLY {path} DROP CONSTRAINT {name};"),
                    ..table.sub_item("CONSTRAINT", name)
                };
                self.add_key(table, item);
            }
            let unchecked = table.relation.constraints.iter().filter(|key| !key.valid);
            let statements = ddl::unchecked_constraints(&table.relation);
            for (check, definition) in unchecked.zip(statements) {
                let name = &check.identifier;
                let id = self.add(Item {
                    definition,
                    drop: format!("ALTER TABLE {path} DROP CONSTRAINT {name};"),
                    ..table.sub_item("CHECK CONSTRAINT", name)
                });
                self.keys.entry(table.oid).or_default().push(id);
            }
            let indexes = table.relation.indexes.iter().filter(|i| !i.constraint);
            let statements = ddl::create_indexes(&table.relation);
            for (index, definition) in indexes.zip(statements) {
                let name = unquoted(last_part(&index.identifier));
                let drop = if table.is_partition() {
                    String::new()
                } else {
                    format!("DROP INDEX {};", index.identifier)
                };
                let item = Item {
                    definition,
                    drop,
                    ..table.item("INDEX", &name)
                };
                self.add_key(table, item);
            }
        }
    }

    fn add_extras(&mut self, extras: &[Extra]) {
        for extra in extras {
            let table = self.ids.get(&(PG_CLASS, extra.relation)).copied();
            let keys = self.keys.get(&extra.relation).into_iter().flatten();
            self.add(Item {
                node: extra.node,
                schema: Some(extra.schema.clone()),
                needs: table.into_iter().chain(keys.copied()).collect(),
                definition: extra.definition.clone(),
                drop: extra.drop.clone(),
                ..Item::new(&extra.kind, &extra.tag, Section::PostData)
            });
        }
    }

    fn add_triggers(&mut self, tables: &[Table]) {
        for table in tables {
            let path = &table.relation.identifier;
            let mut triggers = table.relation.triggers.iter().filter(|t| !t.inherited);
            let mut needs = vec![table.id];
            needs.extend(self.keys.get(&table.oid).into_iter().flatten());
            for statement in ddl::create_triggers(&table.relation) {
                let is_state = statement.starts_with("ALTER TABLE ");
                if is_state && let Some(last) = self.items.last_mut() {
                    last.definition.push_str("\n\n");
                    last.definition.push_str(&statement);
                } else if let Some(trigger) = triggers.next() {
                    let name = &trigger.identifier;
                    needs.push(self.add(Item {
                        definition: statement,
                        drop: format!("DROP TRIGGER {name} ON {path};"),
                        ..table.sub_item("TRIGGER", name)
                    }));
                }
            }
            self.add_comments(table.comments.clone(), &needs);
        }
    }

    fn add_foreign_keys(&mut self, table: &Table, catalog: &Catalog) {
        let path = &table.relation.identifier;
        let mut keys = table
            .relation
            .foreign_keys
            .iter()
            .filter(|key| !key.inherited);
        for statement in ddl::add_foreign_keys(&table.relation) {
            if statement.starts_with("COMMENT ON ") {
                let key = self.items.len() as u32;
                self.add_comments(vec![statement], &[key]);
                continue;
            }
            let Some(key) = keys.next() else { continue };
            let name = &key.identifier;
            let mut item = table.sub_item("FK CONSTRAINT", name);
            if let Some(target) = catalog.referenced.get(&(table.oid, name.clone())) {
                item.needs.extend(self.ids.get(&(PG_CLASS, *target)));
                item.needs
                    .extend(self.keys.get(target).into_iter().flatten());
            }
            self.add(Item {
                definition: statement,
                drop: format!("ALTER TABLE {path} DROP CONSTRAINT {name};"),
                ..item
            });
        }
    }

    fn add_comments(&mut self, comments: Vec<String>, needs: &[u32]) {
        for comment in comments {
            let target = comment.trim_start_matches("COMMENT ON ").split(" IS ");
            let target = target.into_iter().next().unwrap_or_default().to_owned();
            self.add(Item {
                needs: needs.to_vec(),
                definition: comment,
                ..Item::new("COMMENT", target, Section::PostData)
            });
        }
    }

    fn add_refreshes(&mut self, tables: &[Table], catalog: &Catalog) {
        let mut refreshes = HashMap::new();
        let is_filled = |table: &&Table| table.relation.kind == "m" && table.relation.populated;
        for table in tables.iter().filter(is_filled) {
            let reached = catalog.links.reach((PG_CLASS, table.oid));
            let earlier = reached.iter().filter_map(|node| refreshes.get(node));
            let mut item = table.item("MATERIALIZED VIEW DATA", &table.name);
            item.needs.extend(earlier);
            item.definition = format!("REFRESH MATERIALIZED VIEW {};", table.relation.identifier);
            refreshes.insert((PG_CLASS, table.oid), self.add(item));
        }
    }

    async fn add_event_triggers(&mut self, session: &Session) -> Result<(), AppError> {
        let found = select(session, EVENT_TRIGGERS, &[], |row| {
            Ok(Item {
                node: (row.try_get(0)?, row.try_get(1)?),
                definition: row.try_get(3)?,
                drop: row.try_get(4)?,
                ..Item::new(
                    "EVENT TRIGGER",
                    row.try_get::<_, String>(2)?,
                    Section::PostData,
                )
            })
        });
        let mut nodes = Vec::new();
        let mut ids = Vec::new();
        for trigger in found.await? {
            nodes.push(trigger.node);
            ids.push(self.add(trigger));
        }
        self.add_comments(contents::comments(session, &nodes).await?, &ids);
        Ok(())
    }

    async fn write(
        &self,
        session: &Session,
        first_late: usize,
        large_objects: &LargeObjects,
        large_objects_id: Option<u32>,
        output: &mut Output<'_>,
    ) -> Result<(), AppError> {
        let found = select(session, START, &[], |row| {
            Ok((
                row.try_get::<_, String>(0)?,
                row.try_get::<_, String>(1)?,
                row.try_get::<_, Vec<i32>>(2)?,
            ))
        });
        let (database, server_version, time) = found.await?.pop().ok_or(ErrorCode::Unexpected)?;
        let extra = large_objects.count + large_objects.comments;
        let start = Start {
            time: time.try_into().map_err(|_| ErrorCode::Unexpected)?,
            database: &database,
            server_version: &server_version,
            entries: self.items.len() + extra.unsigned_abs() as usize,
        };
        write_start(&start, output).await?;
        let (early, late) = self.items.split_at(first_late);
        for (id, item) in (1..).zip(early) {
            write_item(id, item, output).await?;
        }
        if large_objects_id.is_some() {
            let next_id = self.items.len() as u32 + 1;
            write_large_object_items(session, next_id, output).await?;
        }
        for (id, item) in (first_late as u32 + 1..).zip(late) {
            write_item(id, item, output).await?;
        }
        for (id, copy) in &self.rows {
            start_block(ROWS_BLOCK, *id, output).await?;
            let mut packer = Packer::new();
            let mut rows = start_copy_out(session, copy).await?;
            while let Some(row) = next_row(&mut rows).await? {
                packer.write(&row, output).await?;
            }
            packer.write(END_OF_ROWS, output).await?;
            packer.finish(output).await?;
        }
        if let Some(id) = large_objects_id {
            write_large_objects(session, id, output).await?;
        }
        Ok(())
    }
}

fn inherit(relation: &mut Relation, inherited: &Inherited) -> Vec<String> {
    let alter = format!("ALTER TABLE ONLY {} ALTER COLUMN", relation.identifier);
    let parents = relation.parents.drain(..);
    relation.inherits = parents.map(|parent| parent.identifier).collect();
    let is_inherited = |column: &mut Column| {
        inherited.columns.contains(&column.identifier) && column.identity.is_none()
    };
    let mut changes = Vec::new();
    for column in relation.columns.extract_if(.., is_inherited) {
        let name = &column.identifier;
        if column.generated.is_empty() {
            changes.push(match &column.default {
                Some(default) => format!("{alter} {name} SET DEFAULT {default};"),
                None => format!("{alter} {name} DROP DEFAULT;"),
            });
        }
        if inherited.not_null.contains(name) {
            changes.push(format!("{alter} {name} SET NOT NULL;"));
        }
    }
    let own = relation.columns.iter().filter(|column| {
        let is_plain = column.default.is_none() && column.identity.is_none();
        is_plain && inherited.own_columns.contains(&column.identifier)
    });
    changes.extend(own.map(|column| format!("{alter} {} DROP DEFAULT;", column.identifier)));
    let checks = &mut relation.constraints;
    checks.retain(|check| !inherited.checks.contains(&check.identifier));
    changes
}

async fn count_large_objects(session: &Session) -> Result<LargeObjects, AppError> {
    let found = select(session, COUNT_LARGE_OBJECTS, &[], |row| {
        Ok(LargeObjects {
            count: row.try_get(0)?,
            comments: row.try_get(1)?,
        })
    });
    Ok(found.await?.pop().ok_or(ErrorCode::Unexpected)?)
}

async fn next_large_objects(
    session: &Session,
    after: u32,
) -> Result<Vec<(u32, Option<String>)>, AppError> {
    let params: Params = &[(&after, Type::OID)];
    select(session, NEXT_LARGE_OBJECTS, params, |row| {
        Ok((row.try_get(0)?, row.try_get(1)?))
    })
    .await
}

async fn write_large_object_items(
    session: &Session,
    mut id: u32,
    output: &mut Output<'_>,
) -> Result<(), AppError> {
    let mut last = 0;
    loop {
        let objects = next_large_objects(session, last).await?;
        let Some((end, _)) = objects.last() else {
            return Ok(());
        };
        last = *end;
        for (object, comment) in objects {
            let item = Item {
                node: (PG_LARGEOBJECT, object),
                definition: format!("SELECT pg_catalog.lo_create('{object}');"),
                drop: format!("SELECT pg_catalog.lo_unlink('{object}');"),
                ..Item::new("BLOB", object.to_string(), Section::PreData)
            };
            write_item(id, &item, output).await?;
            id += 1;
            if let Some(comment) = comment {
                let target = format!("LARGE OBJECT {object}");
                let item = Item {
                    definition: format!("COMMENT ON {target} IS {comment};"),
                    needs: vec![id - 1],
                    ..Item::new("COMMENT", target, Section::PreData)
                };
                write_item(id, &item, output).await?;
                id += 1;
            }
        }
    }
}

async fn write_large_objects(
    session: &Session,
    id: u32,
    output: &mut Output<'_>,
) -> Result<(), AppError> {
    start_block(LARGE_OBJECTS_BLOCK, id, output).await?;
    let mut last = 0;
    loop {
        let objects = next_large_objects(session, last).await?;
        let Some((end, _)) = objects.last() else {
            return output.write(&integer(0)).await;
        };
        last = *end;
        for (object, _) in objects {
            output.write(&integer(object as i32)).await?;
            let mut packer = Packer::new();
            let mut offset: i64 = 0;
            loop {
                let params: Params = &[
                    (&object, Type::OID),
                    (&offset, Type::INT8),
                    (&LARGE_OBJECT_PART, Type::INT4),
                ];
                let found = select(session, READ_LARGE_OBJECT, params, |row| {
                    row.try_get::<_, Vec<u8>>(0)
                });
                let part = found.await?.pop().unwrap_or_default();
                packer.write(&part, output).await?;
                if part.len() < LARGE_OBJECT_PART as usize {
                    break;
                }
                offset += part.len() as i64;
            }
            packer.finish(output).await?;
        }
    }
}

fn in_brackets(columns: &str) -> String {
    if columns.is_empty() {
        String::new()
    } else {
        format!(" ({columns})")
    }
}

fn unquoted(identifier: &str) -> String {
    let inner = identifier
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'));
    inner.map_or_else(
        || identifier.to_owned(),
        |inner| inner.replace("\"\"", "\""),
    )
}

fn last_part(path: &str) -> &str {
    let mut is_quoted = false;
    let place = path.find(|letter| {
        is_quoted ^= letter == '"';
        letter == '.' && !is_quoted
    });
    place.map_or(path, |place| &path[place + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_quotes_off_names() {
        for (identifier, name) in [
            ("shop", "shop"),
            ("\"Kho \"\"1\"\"\"", "Kho \"1\""),
            ("\"\"\"\"", "\""),
        ] {
            assert_eq!(unquoted(identifier), name);
        }
        for path in ["shop.\"a.b\"", "\"a.\"\"\".\"a.b\"", "\"a.b\""] {
            assert_eq!(unquoted(last_part(path)), "a.b");
        }
    }
}
