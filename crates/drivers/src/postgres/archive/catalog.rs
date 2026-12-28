use std::collections::{HashMap, HashSet};

use ig_core::AppError;
use tokio_postgres::{
    Error, Row,
    types::{ToSql, Type},
};

use crate::postgres::{
    browse::collect, contents::Links, errors::while_querying, session::Session, structure::Node,
};

pub const QUALIFY_NAMES: &str = "SET LOCAL search_path TO ''";
const NAMES: &str = "\
SELECT w.class, w.id, n.nspname,
    COALESCE(c.relname, t.typname, l.collname, x.extname, s.srvname, CASE WHEN p.oid <> 0 THEN
        concat(p.proname, '(', (
            SELECT string_agg(format_type(a.type, NULL), ', ' ORDER BY a.position)
            FROM unnest(p.proargtypes) WITH ORDINALITY a (type, position)
        ), ')')
    END) AS tag,
    CASE WHEN t.typtype = 'd' THEN 'DOMAIN' WHEN t.oid <> 0 THEN 'TYPE'
        ELSE upper(o.type) END AS kind,
    CASE WHEN o.type = 'aggregate' THEN regexp_replace(o.identity, '\\(\\)$', '(*)')
        ELSE o.identity END AS identity,
    m.amname
FROM unnest($1::oid[], $2::oid[]) w (class, id)
LEFT JOIN pg_class c ON w.class = 'pg_class'::regclass AND c.oid = w.id
LEFT JOIN pg_type t ON w.class = 'pg_type'::regclass AND t.oid = w.id
LEFT JOIN pg_proc p ON w.class = 'pg_proc'::regclass AND p.oid = w.id
LEFT JOIN pg_collation l ON w.class = 'pg_collation'::regclass AND l.oid = w.id
LEFT JOIN pg_extension x ON w.class = 'pg_extension'::regclass AND x.oid = w.id
LEFT JOIN pg_foreign_server s ON w.class = 'pg_foreign_server'::regclass AND s.oid = w.id
LEFT JOIN pg_namespace n
    ON n.oid = COALESCE(c.relnamespace, t.typnamespace, p.pronamespace, l.collnamespace)
LEFT JOIN pg_am m ON m.oid = c.relam AND c.relkind IN ('r', 'm')
CROSS JOIN LATERAL pg_identify_object(w.class, w.id, 0) o";

const INHERITED: &str = "\
SELECT a.attrelid AS id, quote_ident(a.attname) AS name, a.attislocal AS is_local, false AS is_check,
    a.attnotnull AND (NOT bool_or(COALESCE(p.attnotnull, false)) OR EXISTS (
        SELECT FROM pg_constraint k
        WHERE k.conrelid = a.attrelid AND k.contype = 'n' AND k.conkey[1] = a.attnum AND k.conislocal
    )) AS sets_not_null
FROM pg_attribute a
JOIN pg_inherits i ON i.inhrelid = a.attrelid
LEFT JOIN pg_attribute p ON p.attrelid = i.inhparent AND p.attname = a.attname
WHERE a.attrelid = ANY ($1) AND a.attnum > 0 AND NOT a.attisdropped AND a.attinhcount > 0
GROUP BY a.attrelid, a.attnum, a.attname, a.attislocal, a.attnotnull
UNION ALL
SELECT conrelid, quote_ident(conname), conislocal, true, false
FROM pg_constraint
WHERE conrelid = ANY ($1) AND contype = 'c' AND coninhcount > 0";

const KEYS_NEEDED_BY_VIEWS: &str = "\
SELECT DISTINCT k.conrelid, quote_ident(k.conname)
FROM pg_constraint k
JOIN pg_depend d ON d.refclassid = 'pg_constraint'::regclass AND d.refobjid = k.oid
WHERE d.classid IN ('pg_rewrite'::regclass, 'pg_proc'::regclass)";

const REFERENCED: &str = "\
SELECT conrelid, quote_ident(conname), confrelid FROM pg_constraint
WHERE contype = 'f' AND conrelid = ANY ($1)";

const TABLE_SETTINGS: &str = "\
WITH relation AS (
    SELECT c.*, format('ALTER TABLE ONLY %I.%I ', n.nspname, c.relname) AS alter
    FROM pg_class c
    JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE c.oid = ANY ($1) AND c.relkind IN ('r', 'p', 'm', 'f')
)
SELECT oid, concat(alter, 'OF ', format_type(reloftype, NULL), ';') FROM relation WHERE reloftype <> 0
UNION ALL
SELECT r.oid, concat(r.alter, 'ALTER COLUMN ', quote_ident(a.attname), ' ', s.setting, ';')
FROM relation r
JOIN pg_attribute a ON a.attrelid = r.oid AND a.attnum > 0 AND NOT a.attisdropped
JOIN pg_type t ON t.oid = a.atttypid
CROSS JOIN LATERAL (SELECT to_jsonb(a) AS fields) f
CROSS JOIN LATERAL (VALUES
    (CASE WHEN a.attstorage <> t.typstorage THEN 'SET STORAGE ' || CASE a.attstorage
        WHEN 'p' THEN 'PLAIN' WHEN 'e' THEN 'EXTERNAL' WHEN 'm' THEN 'MAIN' ELSE 'EXTENDED' END END),
    (CASE f.fields ->> 'attcompression'
        WHEN 'p' THEN 'SET COMPRESSION pglz' WHEN 'l' THEN 'SET COMPRESSION lz4' END),
    (CASE WHEN (f.fields ->> 'attstattarget')::integer >= 0
        THEN 'SET STATISTICS ' || (f.fields ->> 'attstattarget') END),
    ('SET (' || array_to_string(a.attoptions, ', ') || ')')
) s (setting)
WHERE s.setting IS NOT NULL
UNION ALL
SELECT r.oid, concat(r.alter, 'SET (', (
    SELECT string_agg(concat('toast.', quote_ident(o.option_name), ' = ', quote_literal(o.option_value)), ', ')
    FROM pg_options_to_table(t.reloptions) o
), ');')
FROM relation r
JOIN pg_class t ON t.oid = r.reltoastrelid AND t.reloptions IS NOT NULL
UNION ALL
SELECT oid, concat(alter, 'REPLICA IDENTITY ', CASE relreplident WHEN 'f' THEN 'FULL' ELSE 'NOTHING' END, ';')
FROM relation
WHERE relreplident IN ('f', 'n') AND relkind IN ('r', 'p')
UNION ALL
SELECT oid, concat(alter, 'FORCE ROW LEVEL SECURITY;') FROM relation WHERE relforcerowsecurity";

const EXTRAS: &str = "\
WITH relation AS (
    SELECT c.*, format('%I.%I', n.nspname, c.relname) AS path, n.nspname
    FROM pg_class c
    JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE c.oid = ANY ($1)
)
SELECT 1 AS position, 0::oid AS class, 0::oid AS id, r.oid AS relation, r.nspname,
    'REPLICA IDENTITY' AS kind, r.relname::text AS tag,
    format('ALTER TABLE ONLY %s REPLICA IDENTITY USING INDEX %I;', r.path, c.relname) AS definition,
    '' AS drop
FROM relation r
JOIN pg_index i ON i.indrelid = r.oid AND i.indisreplident AND r.relreplident = 'i'
JOIN pg_class c ON c.oid = i.indexrelid
UNION ALL
SELECT 2, 0, 0, r.oid, r.nspname, 'CLUSTER', r.relname,
    format('ALTER TABLE %s CLUSTER ON %I;', r.path, c.relname), ''
FROM relation r
JOIN pg_index i ON i.indrelid = r.oid AND i.indisclustered
JOIN pg_class c ON c.oid = i.indexrelid
UNION ALL
SELECT 3, 0, 0, r.oid, r.nspname, 'INDEX SETTINGS', c.relname, format(
    'ALTER INDEX %I.%I ALTER COLUMN %s SET STATISTICS %s;',
    r.nspname, c.relname, a.attnum, a.attstattarget
), ''
FROM relation r
JOIN pg_index i ON i.indrelid = r.oid
JOIN pg_class c ON c.oid = i.indexrelid
JOIN pg_attribute a ON a.attrelid = c.oid AND a.attstattarget >= 0
UNION ALL
SELECT 4, 'pg_statistic_ext'::regclass, s.oid, r.oid, n.nspname, 'STATISTICS', s.stxname,
    pg_get_statisticsobjdef(s.oid) || ';',
    format('DROP STATISTICS %I.%I;', n.nspname, s.stxname)
FROM relation r
JOIN pg_statistic_ext s ON s.stxrelid = r.oid
JOIN pg_namespace n ON n.oid = s.stxnamespace
UNION ALL
SELECT 5, 'pg_rewrite'::regclass, w.oid, r.oid, r.nspname, 'RULE', r.relname || ' ' || w.rulename,
    concat(pg_get_ruledef(w.oid), CASE w.ev_enabled
        WHEN 'D' THEN format(E'\n\nALTER TABLE %s DISABLE RULE %I;', r.path, w.rulename)
        WHEN 'R' THEN format(E'\n\nALTER TABLE %s ENABLE REPLICA RULE %I;', r.path, w.rulename)
        WHEN 'A' THEN format(E'\n\nALTER TABLE %s ENABLE ALWAYS RULE %I;', r.path, w.rulename)
    END),
    format('DROP RULE %I ON %s;', w.rulename, r.path)
FROM relation r
JOIN pg_rewrite w ON w.ev_class = r.oid AND w.rulename <> '_RETURN'
UNION ALL
SELECT 6, 0, 0, r.oid, r.nspname, 'ROW SECURITY', r.relname,
    format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY;', r.path), ''
FROM relation r
WHERE r.relrowsecurity
UNION ALL
SELECT 7, 'pg_policy'::regclass, p.oid, r.oid, r.nspname, 'POLICY', r.relname || ' ' || p.polname,
    concat(
        format('CREATE POLICY %I ON %s', p.polname, r.path),
        CASE WHEN NOT p.polpermissive THEN ' AS RESTRICTIVE' END,
        CASE p.polcmd WHEN 'r' THEN ' FOR SELECT' WHEN 'a' THEN ' FOR INSERT'
            WHEN 'w' THEN ' FOR UPDATE' WHEN 'd' THEN ' FOR DELETE' END,
        CASE WHEN p.polroles <> '{0}' THEN ' TO ' || (
            SELECT string_agg(
                CASE WHEN o.id = 0 THEN 'PUBLIC' ELSE quote_ident(pg_get_userbyid(o.id)) END, ', '
            )
            FROM unnest(p.polroles) o (id)
        ) END,
        ' USING (' || pg_get_expr(p.polqual, p.polrelid) || ')',
        ' WITH CHECK (' || pg_get_expr(p.polwithcheck, p.polrelid) || ')',
        ';'
    ),
    format('DROP POLICY %I ON %s;', p.polname, r.path)
FROM relation r
JOIN pg_policy p ON p.polrelid = r.oid
ORDER BY position, nspname, tag, definition";

pub type Params<'a> = &'a [(&'a (dyn ToSql + Sync), Type)];

pub struct Name {
    pub schema: Option<String>,
    pub tag: String,
    pub kind: String,
    pub identity: String,
    pub access_method: Option<String>,
}

pub struct Extra {
    pub node: Node,
    pub relation: u32,
    pub schema: String,
    pub kind: String,
    pub tag: String,
    pub definition: String,
    pub drop: String,
}

#[derive(Default)]
pub struct Inherited {
    pub columns: HashSet<String>,
    pub own_columns: HashSet<String>,
    pub checks: HashSet<String>,
    pub not_null: HashSet<String>,
}

pub struct Catalog {
    pub links: Links,
    pub names: HashMap<Node, Name>,
    pub settings: HashMap<u32, Vec<String>>,
    pub inherited: HashMap<u32, Inherited>,
    pub keys_of_views: HashSet<(u32, String)>,
    pub referenced: HashMap<(u32, String), u32>,
}

impl Catalog {
    pub async fn read(
        session: &Session,
        links: Links,
        nodes: &[Node],
        relations: &[u32],
    ) -> Result<Self, AppError> {
        let (classes, ids): (Vec<_>, Vec<_>) = nodes.iter().copied().unzip();
        let of_nodes: Params = &[(&classes, Type::OID_ARRAY), (&ids, Type::OID_ARRAY)];
        let of_relations: Params = &[(&relations, Type::OID_ARRAY)];
        let names = select(session, NAMES, of_nodes, |row| {
            let node: Node = (row.try_get(0)?, row.try_get(1)?);
            let name = Name {
                schema: row.try_get(2)?,
                tag: row.try_get(3)?,
                kind: row.try_get(4)?,
                identity: row.try_get(5)?,
                access_method: row.try_get(6)?,
            };
            Ok((node, name))
        });
        let names = names.await?.into_iter().collect();
        let mut settings: HashMap<_, Vec<_>> = HashMap::new();
        let found = select(session, TABLE_SETTINGS, of_relations, |row| {
            Ok((row.try_get::<_, u32>(0)?, row.try_get::<_, String>(1)?))
        });
        for (relation, setting) in found.await? {
            settings.entry(relation).or_default().push(setting);
        }
        let mut inherited: HashMap<_, Inherited> = HashMap::new();
        let found = select(session, INHERITED, of_relations, |row| {
            let relation: u32 = row.try_get(0)?;
            let name: String = row.try_get(1)?;
            let [is_local, is_check, sets_not_null] =
                [row.try_get(2)?, row.try_get(3)?, row.try_get(4)?];
            Ok((relation, name, is_local, is_check, sets_not_null))
        });
        for (relation, name, is_local, is_check, sets_not_null) in found.await? {
            let inherited = inherited.entry(relation).or_default();
            if is_local {
                inherited.own_columns.insert(name);
                continue;
            }
            if sets_not_null {
                inherited.not_null.insert(name.clone());
            }
            if is_check {
                inherited.checks.insert(name);
            } else {
                inherited.columns.insert(name);
            }
        }
        let keys_of_views = select(session, KEYS_NEEDED_BY_VIEWS, &[], |row| {
            Ok((row.try_get(0)?, row.try_get(1)?))
        });
        let referenced = select(session, REFERENCED, of_relations, |row| {
            Ok(((row.try_get(0)?, row.try_get(1)?), row.try_get(2)?))
        });
        Ok(Self {
            links,
            names,
            settings,
            inherited,
            keys_of_views: keys_of_views.await?.into_iter().collect(),
            referenced: referenced.await?.into_iter().collect(),
        })
    }
}

pub async fn read_extras(session: &Session, relations: &[u32]) -> Result<Vec<Extra>, AppError> {
    session.run(QUALIFY_NAMES).await?;
    let params: Params = &[(&relations, Type::OID_ARRAY)];
    select(session, EXTRAS, params, |row| {
        Ok(Extra {
            node: (row.try_get("class")?, row.try_get("id")?),
            relation: row.try_get("relation")?,
            schema: row.try_get("nspname")?,
            kind: row.try_get("kind")?,
            tag: row.try_get("tag")?,
            definition: row.try_get("definition")?,
            drop: row.try_get("drop")?,
        })
    })
    .await
}

pub async fn select<T>(
    session: &Session,
    query: &str,
    params: Params<'_>,
    read: impl Fn(&Row) -> Result<T, Error>,
) -> Result<Vec<T>, AppError> {
    let rows = session
        .query_typed(query, params)
        .await
        .map_err(|error| while_querying(&error))?;
    collect(&rows, read)
}
