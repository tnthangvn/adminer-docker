use std::{
    collections::{BTreeSet, HashMap, HashSet},
    mem,
};

use ig_core::{AppError, ErrorCode, ExportedTable, TablePath};
use tokio_postgres::types::Type;

use super::{
    browse::collect,
    ddl::{self, Dependency},
    errors::while_querying,
    export::Member,
    session::Session,
    structure::{self, Node, PG_CLASS},
};

const PG_TYPE: u32 = 1247;
const PG_PROC: u32 = 1255;
const PG_NAMESPACE: u32 = 2615;
const PG_EXTENSION: u32 = 3079;
const QUALIFY_NAMES: &str = "SET LOCAL search_path TO ''";

const SCHEMA: &str = "SELECT oid, quote_ident(nspname) FROM pg_namespace WHERE nspname = $1";

const TABLES: &str = "\
SELECT c.relname
FROM pg_class c
WHERE c.relnamespace = $1 AND c.relkind::text = ANY ($2) AND NOT EXISTS (
    SELECT FROM pg_depend d
    WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype = 'e'
) AND NOT EXISTS (
    SELECT FROM pg_inherits i
    JOIN pg_class p ON p.oid = i.inhparent
    WHERE i.inhrelid = c.oid AND c.relispartition AND p.relnamespace = c.relnamespace
)
ORDER BY c.relname";

const MEMBERS: &str = "\
SELECT o.class, o.id
FROM (
    SELECT 'pg_class'::regclass::oid AS class, oid AS id, relnamespace AS namespace
    FROM pg_class
    WHERE relkind = 'S'
    UNION ALL
    SELECT 'pg_type'::regclass, t.oid, t.typnamespace
    FROM pg_type t
    LEFT JOIN pg_class c ON c.oid = t.typrelid
    WHERE t.typtype IN ('e', 'd', 'r') OR c.relkind = 'c'
    UNION ALL
    SELECT 'pg_collation'::regclass, oid, collnamespace FROM pg_collation
    UNION ALL
    SELECT 'pg_proc'::regclass, oid, pronamespace FROM pg_proc
) o
WHERE o.namespace = $1 AND NOT EXISTS (
    SELECT FROM pg_depend d
    WHERE d.classid = o.class AND d.objid = o.id AND (
        d.deptype = 'e'
        OR d.deptype = 'i' AND o.class IN ('pg_class'::regclass, 'pg_proc'::regclass)
    )
)";

const LINKS: &str = "\
SELECT DISTINCT
    CASE
        WHEN w.oid IS NOT NULL OR a.oid IS NOT NULL OR k.conrelid <> 0 THEN 'pg_class'::regclass
        WHEN k.contypid <> 0 OR c.relkind = 'c' THEN 'pg_type'::regclass
        ELSE d.classid
    END::oid AS class,
    COALESCE(
        w.ev_class, a.adrelid, NULLIF(k.conrelid, 0), NULLIF(k.contypid, 0),
        CASE WHEN c.relkind = 'c' THEN c.reltype END, d.objid
    ) AS id,
    CASE
        WHEN yc.relkind <> 'c' THEN 'pg_class'::regclass
        WHEN rc.oid IS NOT NULL THEN 'pg_type'::regclass
        ELSE d.refclassid
    END::oid AS target_class,
    CASE WHEN yc.relkind <> 'c' THEN yc.oid
        ELSE COALESCE(rc.reltype, m.rngtypid, y.oid, d.refobjid) END AS target_id,
    d.classid = 'pg_proc'::regclass AND d.deptype = 'i' AS internal
FROM pg_depend d
LEFT JOIN pg_rewrite w ON d.classid = 'pg_rewrite'::regclass AND w.oid = d.objid
LEFT JOIN pg_attrdef a ON d.classid = 'pg_attrdef'::regclass AND a.oid = d.objid
LEFT JOIN pg_constraint k ON d.classid = 'pg_constraint'::regclass AND k.oid = d.objid
LEFT JOIN pg_class c ON d.classid = 'pg_class'::regclass AND c.oid = d.objid
LEFT JOIN pg_type t ON d.refclassid = 'pg_type'::regclass AND t.oid = d.refobjid
LEFT JOIN pg_type y ON y.oid = CASE WHEN t.typcategory = 'A' THEN t.typelem ELSE t.oid END
LEFT JOIN pg_class yc ON yc.oid = y.typrelid
LEFT JOIN pg_range m ON m.rngmultitypid = y.oid
LEFT JOIN pg_class rc ON d.refclassid = 'pg_class'::regclass AND rc.oid = d.refobjid
    AND rc.relkind = 'c'
WHERE d.objid >= 16384 AND d.refobjid >= 16384 AND d.deptype <> 'e'
    AND c.relkind IS DISTINCT FROM 'S' AND k.contype IS DISTINCT FROM 'f'
ORDER BY class, id, target_class, target_id";

const AGGREGATES: &str = "\
SELECT p.oid, quote_ident(n.nspname) AS schema, concat(
    'CREATE OR REPLACE AGGREGATE ', quote_ident(n.nspname), '.', quote_ident(p.proname),
    '(', CASE WHEN p.pronargs = 0 THEN '*' ELSE pg_get_function_arguments(p.oid) END, E') (\n    ',
    concat_ws(E',\n    ',
        'SFUNC = ' || a.aggtransfn,
        'STYPE = ' || format_type(a.aggtranstype, NULL),
        'SSPACE = ' || NULLIF(a.aggtransspace, 0),
        'FINALFUNC = ' || NULLIF(a.aggfinalfn::oid, 0)::regproc,
        CASE WHEN a.aggfinalextra THEN 'FINALFUNC_EXTRA' END,
        CASE WHEN a.aggfinalfn <> 0 THEN 'FINALFUNC_MODIFY = ' || f.name END,
        'COMBINEFUNC = ' || NULLIF(a.aggcombinefn::oid, 0)::regproc,
        'SERIALFUNC = ' || NULLIF(a.aggserialfn::oid, 0)::regproc,
        'DESERIALFUNC = ' || NULLIF(a.aggdeserialfn::oid, 0)::regproc,
        'INITCOND = ' || quote_literal(a.agginitval),
        'MSFUNC = ' || NULLIF(a.aggmtransfn::oid, 0)::regproc,
        'MINVFUNC = ' || NULLIF(a.aggminvtransfn::oid, 0)::regproc,
        'MSTYPE = ' || format_type(NULLIF(a.aggmtranstype, 0), NULL),
        'MSSPACE = ' || NULLIF(a.aggmtransspace, 0),
        'MFINALFUNC = ' || NULLIF(a.aggmfinalfn::oid, 0)::regproc,
        CASE WHEN a.aggmfinalextra THEN 'MFINALFUNC_EXTRA' END,
        CASE WHEN a.aggmfinalfn <> 0 THEN 'MFINALFUNC_MODIFY = ' || mf.name END,
        'MINITCOND = ' || quote_literal(a.aggminitval),
        (
            SELECT format('SORTOP = OPERATOR(%I.%s)', o.nspname, s.oprname)
            FROM pg_operator s
            JOIN pg_namespace o ON o.oid = s.oprnamespace
            WHERE s.oid = a.aggsortop
        ),
        CASE p.proparallel WHEN 's' THEN 'PARALLEL = SAFE'
            WHEN 'r' THEN 'PARALLEL = RESTRICTED' END,
        CASE WHEN a.aggkind = 'h' THEN 'HYPOTHETICAL' END
    ),
    E'\n);'
) AS definition
FROM pg_aggregate a
JOIN pg_proc p ON p.oid = a.aggfnoid
JOIN pg_namespace n ON n.oid = p.pronamespace
JOIN (VALUES ('r', 'READ_ONLY'), ('s', 'SHAREABLE'), ('w', 'READ_WRITE')) f (code, name)
    ON f.code = a.aggfinalmodify::text
JOIN (VALUES ('r', 'READ_ONLY'), ('s', 'SHAREABLE'), ('w', 'READ_WRITE')) mf (code, name)
    ON mf.code = a.aggmfinalmodify::text
WHERE p.oid >= 16384 AND NOT EXISTS (
    SELECT FROM pg_depend d
    WHERE d.classid = 'pg_proc'::regclass AND d.objid = p.oid AND d.deptype = 'e'
)
ORDER BY n.nspname, p.proname, p.oid";

const EXTENSIONS: &str = "\
SELECT x.oid, quote_ident(x.extname) AS name, quote_ident(n.nspname) AS schema
FROM pg_extension x
JOIN pg_namespace n ON n.oid = x.extnamespace
WHERE quote_ident(n.nspname) = ANY ($1)
ORDER BY x.oid";

const DROP: &str = "\
SELECT format(
    'DROP %s IF EXISTS %s;',
    CASE WHEN r.class = 'pg_proc'::regclass THEN 'ROUTINE' ELSE 'TYPE' END, o.identity
)
FROM unnest($1::oid[], $2::oid[]) r (class, id)
CROSS JOIN LATERAL pg_identify_object(r.class, r.id, 0) o";

const COMMENTS: &str = "\
SELECT concat('COMMENT ON ', CASE o.type
    WHEN 'composite type column' THEN 'COLUMN ' || o.identity
    WHEN 'domain constraint' THEN format('CONSTRAINT %I ON DOMAIN %s', k.conname, y.identity)
    WHEN 'aggregate' THEN 'AGGREGATE ' || regexp_replace(o.identity, '\\(\\)$', '(*)')
    ELSE upper(o.type) || ' ' || o.identity
END, ' IS ', quote_literal(s.description), ';')
FROM pg_description s
LEFT JOIN pg_constraint k ON s.classoid = 'pg_constraint'::regclass AND k.oid = s.objoid
    AND k.contypid <> 0
LEFT JOIN pg_class c ON s.classoid = 'pg_class'::regclass AND c.oid = s.objoid AND c.relkind = 'c'
JOIN unnest($1::oid[], $2::oid[]) w (class, id) ON CASE
    WHEN k.oid IS NOT NULL THEN w.class = 'pg_type'::regclass AND w.id = k.contypid
    WHEN c.oid IS NOT NULL THEN w.class = 'pg_type'::regclass AND w.id = c.reltype
    ELSE w.class = s.classoid AND w.id = s.objoid
END
CROSS JOIN LATERAL pg_identify_object(s.classoid, s.objoid, s.objsubid) o
LEFT JOIN LATERAL pg_identify_object('pg_type'::regclass, k.contypid, 0) y ON k.oid IS NOT NULL
WHERE s.objoid >= 16384 AND s.classoid <> 'pg_extension'::regclass
ORDER BY 1";

const LEFT_OUT: &str = "\
SELECT DISTINCT o.type || ' ' || o.identity
FROM pg_depend d
LEFT JOIN pg_rewrite w ON d.classid = 'pg_rewrite'::regclass AND w.oid = d.objid
LEFT JOIN pg_class c ON d.classid = 'pg_class'::regclass AND c.oid = d.objid
CROSS JOIN LATERAL pg_identify_object(d.classid, d.objid, 0) o
WHERE (d.refclassid, d.refobjid) IN (SELECT * FROM unnest($1::oid[], $2::oid[]))
    AND (d.classid, d.objid) NOT IN (SELECT * FROM unnest($1::oid[], $2::oid[]))
    AND w.rulename IS DISTINCT FROM '_RETURN' AND c.relkind IS DISTINCT FROM 'c'
    AND (
        d.refclassid = 'pg_namespace'::regclass
        OR d.classid IN (
            'pg_cast'::regclass, 'pg_policy'::regclass, 'pg_rewrite'::regclass,
            'pg_statistic_ext'::regclass
        )
    )
    AND NOT EXISTS (
        SELECT FROM pg_depend x
        WHERE x.classid = d.classid AND x.objid = d.objid AND (
            x.deptype IN ('e', 'i')
            OR x.deptype = 'a' AND x.classid NOT IN (
                'pg_cast'::regclass, 'pg_policy'::regclass, 'pg_rewrite'::regclass,
                'pg_statistic_ext'::regclass
            )
        )
    )
UNION
SELECT 'row security of table ' || o.identity
FROM pg_class c
CROSS JOIN LATERAL pg_identify_object('pg_class'::regclass, c.oid, 0) o
WHERE c.relrowsecurity
    AND ('pg_class'::regclass, c.oid) IN (SELECT * FROM unnest($1::oid[], $2::oid[]))
UNION
SELECT format('extension %I, functions may need it', x.extname)
FROM pg_extension x
WHERE $3 AND x.oid >= 16384
    AND ('pg_extension'::regclass, x.oid) NOT IN (SELECT * FROM unnest($1::oid[], $2::oid[]))
ORDER BY 1";

const PUBLICATIONS: &str = "\
SELECT format('publication %I of table %s', p.pubname, o.identity),
    format('ALTER PUBLICATION %I ADD TABLE ONLY %s', p.pubname, o.identity)
FROM pg_publication_rel r
JOIN pg_publication p ON p.oid = r.prpubid
CROSS JOIN LATERAL pg_identify_object('pg_class'::regclass, r.prrelid, 0) o
WHERE r.prrelid = ANY ($1)
ORDER BY p.pubname, o.identity";

const PUBLICATIONS_WITH_FILTERS: &str = "\
SELECT format('publication %I of table %s', p.pubname, o.identity),
    concat(
        format('ALTER PUBLICATION %I ADD TABLE ONLY %s', p.pubname, o.identity),
        ' (' || (
            SELECT string_agg(quote_ident(a.attname), ', ' ORDER BY a.attnum)
            FROM pg_attribute a
            WHERE a.attrelid = r.prrelid AND a.attnum = ANY (r.prattrs)
        ) || ')',
        ' WHERE (' || pg_get_expr(r.prqual, r.prrelid) || ')'
    )
FROM pg_publication_rel r
JOIN pg_publication p ON p.oid = r.prpubid
CROSS JOIN LATERAL pg_identify_object('pg_class'::regclass, r.prrelid, 0) o
WHERE r.prrelid = ANY ($1)
ORDER BY p.pubname, o.identity";

const FILTERS_PUBLICATIONS: &str =
    "SELECT current_setting('server_version_num')::integer >= 150000";

pub struct Publication {
    pub description: String,
    pub add_table: String,
}

pub struct Contents {
    pub left_out: Vec<String>,
    pub publications: Vec<Publication>,
    pub drops: Vec<String>,
    pub schemas: BTreeSet<String>,
    pub parts: Vec<Part>,
    pub comments: Vec<String>,
}

pub struct Part {
    pub node: Node,
    pub needs_rows: bool,
    pub content: Content,
}

pub enum Content {
    Object(Option<String>, Dependency),
    Aggregate(String, String),
    Relation(ddl::Relation),
}

struct Links {
    targets: HashMap<Node, Vec<Node>>,
    internal: HashSet<Node>,
}

struct Schema {
    oid: u32,
    identifier: String,
}

pub async fn all_tables(
    session: &Session,
    schema: &str,
    kinds: &[&str],
) -> Result<Vec<ExportedTable>, AppError> {
    let schema = find_schema(session, schema).await?;
    let rows = session
        .query_typed(
            TABLES,
            &[(&schema.oid, Type::OID), (&kinds, Type::TEXT_ARRAY)],
        )
        .await
        .map_err(|error| while_querying(&error))?;
    collect(&rows, |row| {
        Ok(ExportedTable {
            name: row.try_get(0)?,
            structure: true,
            data: true,
        })
    })
}

pub async fn read(
    session: &Session,
    everything_in: Option<&str>,
    members: &[Member],
) -> Result<Contents, AppError> {
    let written: Vec<_> = members.iter().filter(|m| m.has_structure).collect();
    let relations: Vec<_> = written.iter().map(|m| (PG_CLASS, m.oid)).collect();
    let schema = match everything_in {
        Some(name) => Some(find_schema(session, name).await?),
        None => None,
    };
    let mut roots = relations.clone();
    if let Some(schema) = &schema {
        let rows = session
            .query_typed(MEMBERS, &[(&schema.oid, Type::OID)])
            .await
            .map_err(|error| while_querying(&error))?;
        roots.extend(collect(&rows, |row| {
            Ok((row.try_get(0)?, row.try_get(1)?))
        })?);
    }
    let links = read_links(session).await?;
    session.run(QUALIFY_NAMES).await?;
    let mut aggregates = read_aggregates(session).await?;
    let used: HashSet<_> = roots.iter().flat_map(|root| links.from(*root)).collect();
    aggregates.retain(|part| roots.contains(&part.node) || used.contains(&part.node));
    roots.extend(aggregates.iter().map(|part| part.node));

    let mut objects = structure::requirements(session, &roots).await?;
    objects.retain(|object| !links.internal.contains(&object.node));
    let mut schemas: BTreeSet<_> = objects
        .iter()
        .filter_map(|object| object.schema.clone())
        .chain(written.iter().map(|member| member.schema.clone()))
        .chain(aggregates.iter().filter_map(|part| match &part.content {
            Content::Aggregate(schema, _) => Some(schema.clone()),
            _ => None,
        }))
        .chain(schema.iter().map(|schema| schema.identifier.clone()))
        .collect();
    let has_functions = objects.iter().any(|object| object.node.0 == PG_PROC);
    let mut parts = Vec::new();
    if has_functions {
        objects.retain(|object| !matches!(object.definition, Dependency::Extension { .. }));
        parts = read_extensions(session, &schemas).await?;
    }
    parts.extend(objects.into_iter().map(|object| Part {
        node: object.node,
        needs_rows: false,
        content: Content::Object(object.schema, object.definition),
    }));
    parts.append(&mut aggregates);
    for (member, node) in written.iter().zip(&relations) {
        parts.push(Part {
            node: *node,
            needs_rows: member.kind == b'm',
            content: Content::Relation(load(session, member).await?),
        });
    }
    let parts = in_order(parts, &links);
    schemas.remove("public");

    let schema_node = schema.map(|schema| (PG_NAMESPACE, schema.oid));
    let mut nodes: Vec<_> = parts.iter().map(|part| part.node).collect();
    nodes.extend(schema_node);
    let lists_extensions = everything_in.is_some() && has_functions;
    let left_out = left_out(session, &nodes, lists_extensions).await?;
    nodes.retain(|node| !relations.contains(node));
    Ok(Contents {
        left_out,
        publications: read_publications(session, &written).await?,
        drops: drop_statements(session, &parts, &links).await?,
        schemas,
        parts,
        comments: read_statements(session, COMMENTS, &nodes).await?,
    })
}

async fn read_publications(
    session: &Session,
    tables: &[&Member],
) -> Result<Vec<Publication>, AppError> {
    let rows = session
        .query_typed(FILTERS_PUBLICATIONS, &[])
        .await
        .map_err(|error| while_querying(&error))?;
    let has_filters = collect(&rows, |row| row.try_get(0))?.contains(&true);
    let query = if has_filters {
        PUBLICATIONS_WITH_FILTERS
    } else {
        PUBLICATIONS
    };
    let tables: Vec<_> = tables.iter().map(|table| table.oid).collect();
    let rows = session
        .query_typed(query, &[(&tables, Type::OID_ARRAY)])
        .await
        .map_err(|error| while_querying(&error))?;
    collect(&rows, |row| {
        Ok(Publication {
            description: row.try_get(0)?,
            add_table: format!("{};", row.try_get::<_, String>(1)?),
        })
    })
}

async fn find_schema(session: &Session, name: &str) -> Result<Schema, AppError> {
    let row = session
        .query_typed_opt(SCHEMA, &[(&name, Type::TEXT)])
        .await
        .map_err(|error| while_querying(&error))?;
    let row = row.ok_or_else(|| {
        let message = format!("schema \"{name}\" does not exist");
        AppError::with_message(ErrorCode::TableNotFound, message)
    })?;
    Ok(Schema {
        oid: row.get(0),
        identifier: row.get(1),
    })
}

impl Links {
    fn from(&self, node: Node) -> impl Iterator<Item = Node> {
        self.targets.get(&node).into_iter().flatten().copied()
    }

    fn reach(&self, start: Node) -> HashSet<Node> {
        let mut reached = HashSet::new();
        let mut pending = vec![start];
        while let Some(node) = pending.pop() {
            pending.extend(self.from(node).filter(|target| reached.insert(*target)));
        }
        reached
    }
}

async fn read_links(session: &Session) -> Result<Links, AppError> {
    let rows = session
        .query_typed(LINKS, &[])
        .await
        .map_err(|error| while_querying(&error))?;
    let rows = collect(&rows, |row| {
        let from: Node = (row.try_get("class")?, row.try_get("id")?);
        let to: Node = (row.try_get("target_class")?, row.try_get("target_id")?);
        Ok((from, to, row.try_get("internal")?))
    })?;
    let mut links = Links {
        targets: HashMap::new(),
        internal: HashSet::new(),
    };
    for (from, to, is_internal) in rows {
        links.targets.entry(from).or_default().push(to);
        if is_internal {
            links.internal.insert(from);
        }
    }
    Ok(links)
}

async fn read_aggregates(session: &Session) -> Result<Vec<Part>, AppError> {
    let rows = session
        .query_typed(AGGREGATES, &[])
        .await
        .map_err(|error| while_querying(&error))?;
    collect(&rows, |row| {
        Ok(Part {
            node: (PG_PROC, row.try_get("oid")?),
            needs_rows: false,
            content: Content::Aggregate(row.try_get("schema")?, row.try_get("definition")?),
        })
    })
}

async fn read_extensions(
    session: &Session,
    schemas: &BTreeSet<String>,
) -> Result<Vec<Part>, AppError> {
    let schemas: Vec<_> = schemas.iter().collect();
    let rows = session
        .query_typed(EXTENSIONS, &[(&schemas, Type::TEXT_ARRAY)])
        .await
        .map_err(|error| while_querying(&error))?;
    collect(&rows, |row| {
        let schema: String = row.try_get("schema")?;
        let extension = Dependency::Extension {
            name: row.try_get("name")?,
            schema: schema.clone(),
        };
        Ok(Part {
            node: (PG_EXTENSION, row.try_get("oid")?),
            needs_rows: false,
            content: Content::Object(Some(schema), extension),
        })
    })
}

async fn load(session: &Session, member: &Member) -> Result<ddl::Relation, AppError> {
    let path = TablePath {
        database: "",
        schema: &member.schema_name,
        table: &member.name,
    };
    Ok(structure::load(session, path).await?.relation)
}

fn in_order(mut parts: Vec<Part>, links: &Links) -> Vec<Part> {
    let mut seen = HashSet::new();
    let mut order = HashMap::new();
    for part in &parts {
        place(part.node, links, &mut seen, &mut order);
    }
    parts.sort_by_key(|part| order[&part.node]);
    let mut late = HashSet::new();
    for part in &mut parts {
        part.needs_rows |= links.from(part.node).any(|target| late.contains(&target));
        if part.needs_rows {
            late.insert(part.node);
        }
    }
    parts
}

fn place(node: Node, links: &Links, seen: &mut HashSet<Node>, order: &mut HashMap<Node, usize>) {
    if seen.insert(node) {
        for target in links.from(node) {
            place(target, links, seen, order);
        }
        order.insert(node, order.len());
    }
}

async fn drop_statements(
    session: &Session,
    parts: &[Part],
    links: &Links,
) -> Result<Vec<String>, AppError> {
    let relations: HashMap<_, _> = parts
        .iter()
        .filter_map(|part| match &part.content {
            Content::Relation(relation) => Some((part.node, relation)),
            _ => None,
        })
        .collect();
    let mut row_users = HashSet::new();
    let mut last = Vec::new();
    for part in parts.iter().rev() {
        if part.node.0 == PG_PROC {
            let mut used = links.reach(part.node);
            used.retain(|node| relations.contains_key(node));
            if !used.is_empty() {
                last.extend(read_statements(session, DROP, &[part.node]).await?);
            }
            row_users.extend(used);
        } else if let Some(view) = relations.get(&part.node)
            && view.view_definition.is_some()
        {
            let kind = view.object_kind();
            last.push(format!("DROP {kind} IF EXISTS {};", view.identifier));
        }
    }
    let mut statements = Vec::new();
    for part in parts.iter().filter(|part| row_users.contains(&part.node)) {
        let relation = relations[&part.node];
        let triggers = relation.triggers.iter().filter(|part| !part.inherited);
        statements.extend(triggers.map(|trigger| {
            let (name, table) = (&trigger.identifier, &relation.identifier);
            format!("DROP TRIGGER IF EXISTS {name} ON {table};")
        }));
        let indexes = relation.indexes.iter().filter(|index| !index.constraint);
        statements
            .extend(indexes.map(|index| format!("DROP INDEX IF EXISTS {};", index.identifier)));
    }
    statements.append(&mut last);
    let mut tables = Vec::new();
    for part in parts.iter().rev() {
        if let Some(relation) = relations.get(&part.node) {
            tables.push(*relation);
        } else if part.node.0 == PG_TYPE
            && links
                .reach(part.node)
                .iter()
                .any(|node| relations.contains_key(node))
        {
            statements.extend(drop_tables(&mem::take(&mut tables)));
            statements.extend(read_statements(session, DROP, &[part.node]).await?);
        }
    }
    statements.extend(drop_tables(&tables));
    Ok(statements)
}

fn drop_tables(relations: &[&ddl::Relation]) -> Vec<String> {
    let mut statements = Vec::new();
    for kind in ["TABLE", "FOREIGN TABLE"] {
        let tables = relations.iter().filter(|table| table.object_kind() == kind);
        let paths: Vec<_> = tables.map(|table| table.identifier.as_str()).collect();
        if !paths.is_empty() {
            statements.push(format!("DROP {kind} IF EXISTS {};", paths.join(", ")));
        }
    }
    statements
}

async fn left_out(
    session: &Session,
    nodes: &[Node],
    lists_extensions: bool,
) -> Result<Vec<String>, AppError> {
    let (classes, ids): (Vec<_>, Vec<_>) = nodes.iter().copied().unzip();
    let rows = session
        .query_typed(
            LEFT_OUT,
            &[
                (&classes, Type::OID_ARRAY),
                (&ids, Type::OID_ARRAY),
                (&lists_extensions, Type::BOOL),
            ],
        )
        .await
        .map_err(|error| while_querying(&error))?;
    collect(&rows, |row| row.try_get(0))
}

async fn read_statements(
    session: &Session,
    query: &str,
    nodes: &[Node],
) -> Result<Vec<String>, AppError> {
    let (classes, ids): (Vec<_>, Vec<_>) = nodes.iter().copied().unzip();
    let rows = session
        .query_typed(
            query,
            &[(&classes, Type::OID_ARRAY), (&ids, Type::OID_ARRAY)],
        )
        .await
        .map_err(|error| while_querying(&error))?;
    collect(&rows, |row| row.try_get(0))
}
