use std::collections::{BTreeSet, HashMap, HashSet};

use ig_core::{
    AppError, ErrorCode, ForeignKey, Identity, Structure, StructureColumn, TableCheck, TableIndex,
    TablePath, TableReference, TableTrigger,
};
use serde::{Deserialize, de::DeserializeOwned};
use tokio_postgres::{
    Client,
    types::{ToSql, Type},
};

use super::{browse::table_kind, column, ddl, errors::while_querying};

const QUALIFY_NAMES: &str = "SET LOCAL search_path TO ''";
const USUAL_NAMES: &str = "SET LOCAL search_path TO DEFAULT";

const RELATION: &str = "\
WITH RECURSIVE target AS (
    SELECT c.*, quote_ident(n.nspname) AS schema_identifier,
        quote_ident(n.nspname) || '.' || quote_ident(c.relname) AS identifier
    FROM pg_class c
    JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = $1 AND c.relname = $2 AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
), foreign_part AS (
    SELECT f.ftrelid, 'SERVER ' || quote_ident(s.srvname) || COALESCE((
        SELECT ' OPTIONS (' || string_agg(
            quote_ident(o.option_name) || ' ' || quote_literal(o.option_value), ', '
        ) || ')'
        FROM pg_options_to_table(f.ftoptions) o
    ), '') AS definition
    FROM pg_foreign_table f
    JOIN pg_foreign_server s ON s.oid = f.ftserver
), member AS (
    SELECT i.inhrelid AS oid, i.inhparent AS parent, 1 AS level
    FROM target t
    JOIN pg_inherits i ON i.inhparent = t.oid
    WHERE t.relkind = 'p'
    UNION ALL
    SELECT i.inhrelid, i.inhparent, m.level + 1
    FROM member m
    JOIN pg_class c ON c.oid = m.oid AND c.relkind = 'p'
    JOIN pg_inherits i ON i.inhparent = m.oid
), foreign_key AS (
    SELECT k.*,
        ARRAY(
            SELECT a.attname
            FROM unnest(k.conkey) WITH ORDINALITY u (attnum, position)
            JOIN pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = u.attnum
            ORDER BY u.position
        ) AS columns,
        ARRAY(
            SELECT a.attname
            FROM unnest(k.confkey) WITH ORDINALITY u (attnum, position)
            JOIN pg_attribute a ON a.attrelid = k.confrelid AND a.attnum = u.attnum
            ORDER BY u.position
        ) AS referenced_columns
    FROM target t
    JOIN pg_constraint k ON k.contype = 'f' AND (k.conrelid = t.oid OR k.confrelid = t.oid)
), action (code, name) AS (
    VALUES ('a', 'NO ACTION'), ('r', 'RESTRICT'), ('c', 'CASCADE'),
        ('n', 'SET NULL'), ('d', 'SET DEFAULT')
)
SELECT json_build_object(
    'oid', t.oid::int8,
    'kind', t.relkind,
    'schema', t.schema_identifier,
    'identifier', t.identifier,
    'unlogged', t.relpersistence = 'u',
    'populated', t.relispopulated,
    'options', (
        SELECT string_agg(quote_ident(o.option_name) || ' = ' || quote_literal(o.option_value), ', ')
        FROM pg_options_to_table(t.reloptions) o
    ),
    'foreign', (SELECT f.definition FROM foreign_part f WHERE f.ftrelid = t.oid),
    'partition_key', CASE WHEN t.relkind = 'p' THEN pg_get_partkeydef(t.oid) END,
    'view_definition', CASE WHEN t.relkind IN ('v', 'm') THEN pg_get_viewdef(t.oid) END,
    'comment_text', obj_description(t.oid, 'pg_class'),
    'comment', quote_literal(obj_description(t.oid, 'pg_class')),
    'columns', ARRAY(
        SELECT json_build_object(
            'identifier', quote_ident(a.attname),
            'type', format_type(a.atttypid, a.atttypmod),
            'options', (
                SELECT string_agg(
                    quote_ident(o.option_name) || ' ' || quote_literal(o.option_value), ', '
                )
                FROM pg_options_to_table(a.attfdwoptions) o
            ),
            'collation', quote_ident(n.nspname) || '.' || quote_ident(l.collname),
            'collation_name', l.collname,
            'default', pg_get_expr(d.adbin, d.adrelid),
            'generated', a.attgenerated,
            'identity', i.definition,
            'identity_mode', a.attidentity,
            'not_null', a.attnotnull,
            'comment', quote_literal(col_description(a.attrelid, a.attnum))
        )
        FROM pg_attribute a
        JOIN pg_type y ON y.oid = a.atttypid
        LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
        LEFT JOIN pg_collation l ON l.oid = a.attcollation AND a.attcollation <> y.typcollation
        LEFT JOIN pg_namespace n ON n.oid = l.collnamespace
        LEFT JOIN LATERAL (
            SELECT json_build_object(
                'always', a.attidentity = 'a',
                'name', CASE WHEN c.relname <> t.relname || '_' || a.attname || '_seq'
                    THEN t.schema_identifier || '.' || quote_ident(c.relname) END,
                'type', format_type(s.seqtypid, NULL),
                'options', to_json(s)
            ) AS definition
            FROM pg_depend p
            JOIN pg_sequence s ON s.seqrelid = p.objid
            JOIN pg_class c ON c.oid = p.objid
            WHERE a.attidentity <> '' AND p.classid = 'pg_class'::regclass AND p.deptype = 'i'
                AND p.refclassid = 'pg_class'::regclass AND p.refobjid = a.attrelid
                AND p.refobjsubid = a.attnum
        ) i ON true
        WHERE a.attrelid = t.oid AND a.attnum > 0 AND NOT a.attisdropped
        ORDER BY a.attnum
    ),
    'constraints', ARRAY(
        SELECT json_build_object(
            'name', k.conname,
            'kind', k.contype,
            'identifier', quote_ident(k.conname),
            'definition', pg_get_constraintdef(k.oid),
            'valid', k.convalidated,
            'comment', quote_literal(obj_description(k.oid, 'pg_constraint'))
        )
        FROM pg_constraint k
        WHERE k.conrelid = t.oid AND k.contype IN ('p', 'u', 'x', 'c')
        ORDER BY array_position('{p,u,x,c}', k.contype::text), k.conname
    ),
    'indexes', ARRAY(
        SELECT json_build_object(
            'name', c.relname,
            'columns', ARRAY(
                SELECT COALESCE(a.attname, pg_get_indexdef(c.oid, u.position::int, false))
                FROM unnest(i.indkey) WITH ORDINALITY u (attnum, position)
                LEFT JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = u.attnum
                    AND u.attnum <> 0
                WHERE u.position <= i.indnkeyatts
                ORDER BY u.position
            ),
            'unique', i.indisunique,
            'primary', i.indisprimary,
            'identifier', t.schema_identifier || '.' || quote_ident(c.relname),
            'definition', replace(
                pg_get_indexdef(c.oid),
                format('INDEX %I ON ONLY ', c.relname),
                format('INDEX %I ON ', c.relname)
            ),
            'constraint', k.oid IS NOT NULL,
            'method', m.amname,
            'rest', CASE WHEN starts_with(w.definition, w.usual_start)
                THEN substr(w.definition, length(w.usual_start) + 1) END,
            'comment', quote_literal(obj_description(c.oid, 'pg_class'))
        )
        FROM pg_index i
        JOIN pg_class c ON c.oid = i.indexrelid
        JOIN pg_am m ON m.oid = c.relam
        LEFT JOIN pg_constraint k ON k.conindid = c.oid AND k.conrelid = t.oid
            AND k.contype IN ('p', 'u', 'x')
        CROSS JOIN LATERAL (
            SELECT CASE
                WHEN k.oid IS NULL THEN replace(
                    pg_get_indexdef(c.oid),
                    format('INDEX %I ON ONLY ', c.relname),
                    format('INDEX %I ON ', c.relname)
                )
                ELSE pg_get_constraintdef(k.oid)
            END AS definition,
            CASE
                WHEN i.indisprimary THEN 'PRIMARY KEY '
                WHEN k.contype = 'u' THEN 'UNIQUE '
                ELSE format(
                    'CREATE %sINDEX %I ON %s USING %I ',
                    CASE WHEN i.indisunique THEN 'UNIQUE ' END, c.relname, t.identifier, m.amname
                )
            END || (
                SELECT '(' || string_agg(quote_ident(a.attname), ', ' ORDER BY u.position) || ')'
                FROM unnest(i.indkey) WITH ORDINALITY u (attnum, position)
                JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = u.attnum
                WHERE u.position <= i.indnkeyatts
            ) AS usual_start
        ) w
        WHERE i.indrelid = t.oid
        ORDER BY i.indisprimary DESC, c.relname
    ),
    'foreign_keys', ARRAY(
        SELECT json_build_object(
            'name', k.conname,
            'columns', k.columns,
            'referenced_schema', n.nspname,
            'referenced_table', c.relname,
            'referenced_columns', k.referenced_columns,
            'on_update', (SELECT x.name FROM action x WHERE x.code = k.confupdtype::text),
            'on_delete', (SELECT x.name FROM action x WHERE x.code = k.confdeltype::text),
            'identifier', quote_ident(k.conname),
            'definition', pg_get_constraintdef(k.oid),
            'inherited', k.conparentid <> 0,
            'rest', CASE WHEN starts_with(w.definition, w.usual_start)
                THEN substr(w.definition, length(w.usual_start) + 1) END,
            'comment', quote_literal(obj_description(k.oid, 'pg_constraint'))
        )
        FROM foreign_key k
        JOIN pg_class c ON c.oid = k.confrelid
        JOIN pg_namespace n ON n.oid = c.relnamespace
        CROSS JOIN LATERAL (
            SELECT pg_get_constraintdef(k.oid) AS definition,
                format(
                    'FOREIGN KEY (%s) REFERENCES %I.%I(%s)',
                    (SELECT string_agg(quote_ident(x), ', ') FROM unnest(k.columns) x),
                    n.nspname, c.relname,
                    (SELECT string_agg(quote_ident(x), ', ') FROM unnest(k.referenced_columns) x)
                )
                || (SELECT CASE WHEN x.code <> 'a' THEN ' ON UPDATE ' || x.name ELSE '' END
                    FROM action x WHERE x.code = k.confupdtype::text)
                || (SELECT CASE WHEN x.code <> 'a' THEN ' ON DELETE ' || x.name ELSE '' END
                    FROM action x WHERE x.code = k.confdeltype::text) AS usual_start
        ) w
        WHERE k.conrelid = t.oid AND NOT EXISTS (
            SELECT FROM pg_constraint p WHERE p.oid = k.conparentid AND p.conrelid = k.conrelid
        )
        ORDER BY k.conname
    ),
    'referenced_by', ARRAY(
        SELECT json_build_object(
            'schema', n.nspname,
            'table', c.relname,
            'name', k.conname,
            'columns', k.columns,
            'referenced_columns', k.referenced_columns
        )
        FROM foreign_key k
        JOIN pg_class c ON c.oid = k.conrelid
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE k.confrelid = t.oid AND k.conparentid = 0
        ORDER BY n.nspname, c.relname, k.conname
    ),
    'triggers', ARRAY(
        SELECT json_build_object(
            'name', g.tgname,
            'identifier', quote_ident(g.tgname),
            'definition', pg_get_triggerdef(g.oid),
            'state', g.tgenabled,
            'inherited', EXISTS (
                SELECT FROM pg_depend p
                WHERE p.classid = 'pg_trigger'::regclass AND p.objid = g.oid AND p.deptype = 'P'
            ),
            'comment', quote_literal(obj_description(g.oid, 'pg_trigger'))
        )
        FROM pg_trigger g
        WHERE g.tgrelid = t.oid AND NOT g.tgisinternal
        ORDER BY g.tgname
    ),
    'partitions', ARRAY(
        SELECT json_build_object(
            'name', c.relname,
            'schema', quote_ident(n.nspname),
            'direct', m.level = 1,
            'identifier', quote_ident(n.nspname) || '.' || quote_ident(c.relname),
            'parent', quote_ident(pn.nspname) || '.' || quote_ident(p.relname),
            'bound', pg_get_expr(c.relpartbound, c.oid),
            'partition_key', CASE WHEN c.relkind = 'p' THEN pg_get_partkeydef(c.oid) END,
            'foreign', (SELECT f.definition FROM foreign_part f WHERE f.ftrelid = c.oid)
        )
        FROM member m
        JOIN pg_class c ON c.oid = m.oid
        JOIN pg_namespace n ON n.oid = c.relnamespace
        JOIN pg_class p ON p.oid = m.parent
        JOIN pg_namespace pn ON pn.oid = p.relnamespace
        ORDER BY m.level, c.relname, n.nspname
    ),
    'parents', ARRAY(
        SELECT json_build_object(
            'identifier', quote_ident(n.nspname) || '.' || quote_ident(c.relname),
            'bound', pg_get_expr(t.relpartbound, t.oid)
        )
        FROM pg_inherits i
        JOIN pg_class c ON c.oid = i.inhparent
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE i.inhrelid = t.oid
        ORDER BY i.inhseqno
    )
)::text
FROM target t";

const DEPENDENCIES: &str = "\
WITH RECURSIVE edge AS (
    SELECT 0::oid AS from_class, 0::oid AS from_id, unnest($1) AS class, unnest($2) AS id
    UNION
    SELECT e.class, e.id, next.class, next.id
    FROM edge e
    CROSS JOIN LATERAL (
        SELECT d.refclassid AS class, d.refobjid AS id
        FROM pg_depend d
        WHERE d.classid = e.class AND d.objid = e.id AND d.refobjid >= 16384
            AND d.deptype IN ('n', 'a', 'i', 'e')
            AND (d.deptype = 'e' OR NOT EXISTS (
                SELECT FROM pg_depend x
                WHERE x.classid = e.class AND x.objid = e.id AND x.deptype = 'e'
            ))
            AND (d.refclassid <> 'pg_class'::regclass OR EXISTS (
                SELECT FROM pg_class r WHERE r.oid = d.refobjid AND r.relkind IN ('S', 'c')
            ))
        UNION ALL
        SELECT d.classid, d.objid
        FROM pg_depend d
        WHERE d.refclassid = e.class AND d.refobjid = e.id
            AND (d.deptype IN ('a', 'i') OR d.deptype = 'S' AND d.classid <> 'pg_trigger'::regclass)
            AND (
                d.classid IN (
                    'pg_attrdef'::regclass, 'pg_constraint'::regclass, 'pg_trigger'::regclass
                )
                OR d.classid = 'pg_rewrite'::regclass AND d.deptype = 'i'
                OR d.classid = 'pg_class'::regclass AND EXISTS (
                    SELECT FROM pg_class r WHERE r.oid = d.objid AND r.relkind IN ('i', 'I', 'c')
                )
            )
    ) next
), needed AS (
    SELECT DISTINCT e.class, e.id
    FROM edge e
    WHERE NOT EXISTS (
        SELECT FROM pg_depend x
        WHERE x.classid = e.class AND x.objid = e.id AND x.deptype = 'e'
    )
), object AS (
    SELECT o.class, o.id, n.nspname, 1 AS position, x.extname AS name,
        json_build_object(
            'kind', 'extension', 'name', quote_ident(x.extname), 'schema', quote_ident(n.nspname)
        ) AS definition
    FROM needed o
    JOIN pg_extension x ON o.class = 'pg_extension'::regclass AND x.oid = o.id
    JOIN pg_namespace n ON n.oid = x.extnamespace
    UNION ALL
    SELECT o.class, o.id, NULL, 2, s.srvname, json_build_object(
        'kind', 'server',
        'definition', 'CREATE SERVER ' || quote_ident(s.srvname)
            || COALESCE(' TYPE ' || quote_literal(s.srvtype), '')
            || COALESCE(' VERSION ' || quote_literal(s.srvversion), '')
            || ' FOREIGN DATA WRAPPER ' || quote_ident(w.fdwname)
            || COALESCE((
                SELECT ' OPTIONS (' || string_agg(
                    quote_ident(p.option_name) || ' ' || quote_literal(p.option_value), ', '
                ) || ')'
                FROM pg_options_to_table(s.srvoptions) p
            ), '')
    )
    FROM needed o
    JOIN pg_foreign_server s ON o.class = 'pg_foreign_server'::regclass AND s.oid = o.id
    JOIN pg_foreign_data_wrapper w ON w.oid = s.srvfdw
    UNION ALL
    SELECT o.class, o.id, n.nspname, 3, l.collname, json_build_object(
        'kind', 'collation',
        'name', quote_ident(n.nspname) || '.' || quote_ident(l.collname),
        'options', concat_ws(', ',
            'provider = ' || CASE l.collprovider
                WHEN 'i' THEN 'icu' WHEN 'b' THEN 'builtin' ELSE 'libc' END,
            CASE WHEN l.collprovider = 'c' THEN
                'lc_collate = ' || quote_literal(j.fields ->> 'collcollate')
                || ', lc_ctype = ' || quote_literal(j.fields ->> 'collctype')
            ELSE 'locale = ' || quote_literal(COALESCE(
                j.fields ->> 'colllocale', j.fields ->> 'colliculocale', j.fields ->> 'collcollate'
            )) END,
            CASE WHEN NOT l.collisdeterministic THEN 'deterministic = false' END,
            'rules = ' || quote_literal(j.fields ->> 'collicurules')
        )
    )
    FROM needed o
    JOIN pg_collation l ON o.class = 'pg_collation'::regclass AND l.oid = o.id
    JOIN pg_namespace n ON n.oid = l.collnamespace
    CROSS JOIN LATERAL (SELECT to_jsonb(l) AS fields) j
    UNION ALL
    SELECT o.class, o.id, n.nspname, 4, c.relname, json_build_object(
        'kind', 'sequence',
        'unlogged', c.relpersistence = 'u',
        'name', quote_ident(n.nspname) || '.' || quote_ident(c.relname),
        'type', format_type(s.seqtypid, NULL),
        'options', to_json(s),
        'owner', (
            SELECT d.refobjid::regclass || '.' || quote_ident(a.attname)
            FROM pg_depend d
            JOIN pg_attribute a ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid
            WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype = 'a'
                AND d.refclassid = 'pg_class'::regclass AND d.refobjid = ANY ($2)
        )
    )
    FROM needed o
    JOIN pg_class c ON o.class = 'pg_class'::regclass AND c.oid = o.id
    JOIN pg_sequence s ON s.seqrelid = c.oid
    JOIN pg_namespace n ON n.oid = c.relnamespace
    UNION ALL
    SELECT o.class, o.id, n.nspname, 5, y.typname, CASE y.typtype
        WHEN 'e' THEN json_build_object(
            'kind', 'enum',
            'name', y.identifier,
            'labels', ARRAY(
                SELECT quote_literal(v.enumlabel)
                FROM pg_enum v
                WHERE v.enumtypid = y.oid
                ORDER BY v.enumsortorder
            )
        )
        WHEN 'd' THEN json_build_object(
            'kind', 'domain',
            'name', y.identifier,
            'definition', concat_ws(' ',
                format_type(y.typbasetype, y.typtypmod),
                (
                    SELECT 'COLLATE ' || quote_ident(ln.nspname) || '.' || quote_ident(l.collname)
                    FROM pg_type b
                    JOIN pg_collation l ON l.oid = y.typcollation AND l.oid <> b.typcollation
                    JOIN pg_namespace ln ON ln.oid = l.collnamespace
                    WHERE b.oid = y.typbasetype
                ),
                'DEFAULT ' || pg_get_expr(y.typdefaultbin, 0),
                CASE WHEN y.typnotnull THEN 'NOT NULL' END
            ),
            'checks', ARRAY(
                SELECT json_build_object(
                    'identifier', quote_ident(k.conname),
                    'definition', pg_get_constraintdef(k.oid),
                    'valid', k.convalidated
                )
                FROM pg_constraint k
                WHERE k.contypid = y.oid AND k.contype = 'c'
                ORDER BY k.conname
            )
        )
        WHEN 'c' THEN json_build_object(
            'kind', 'composite',
            'name', y.identifier,
            'attributes', ARRAY(
                SELECT concat_ws(' ',
                    quote_ident(a.attname),
                    format_type(a.atttypid, a.atttypmod),
                    'COLLATE ' || quote_ident(ln.nspname) || '.' || quote_ident(l.collname)
                )
                FROM pg_attribute a
                JOIN pg_type b ON b.oid = a.atttypid
                LEFT JOIN pg_collation l ON l.oid = a.attcollation
                    AND a.attcollation <> b.typcollation
                LEFT JOIN pg_namespace ln ON ln.oid = l.collnamespace
                WHERE a.attrelid = y.typrelid AND a.attnum > 0 AND NOT a.attisdropped
                ORDER BY a.attnum
            )
        )
        ELSE (
            SELECT json_build_object(
                'kind', 'range',
                'name', y.identifier,
                'options', concat_ws(', ',
                    'subtype = ' || format_type(r.rngsubtype, NULL),
                    (
                        SELECT 'subtype_opclass = '
                            || quote_ident(cn.nspname) || '.' || quote_ident(c.opcname)
                        FROM pg_opclass c
                        JOIN pg_namespace cn ON cn.oid = c.opcnamespace
                        WHERE c.oid = r.rngsubopc AND NOT c.opcdefault
                    ),
                    (
                        SELECT 'collation = '
                            || quote_ident(ln.nspname) || '.' || quote_ident(l.collname)
                        FROM pg_type b
                        JOIN pg_collation l ON l.oid = r.rngcollation AND l.oid <> b.typcollation
                        JOIN pg_namespace ln ON ln.oid = l.collnamespace
                        WHERE b.oid = r.rngsubtype
                    ),
                    'subtype_diff = ' || NULLIF(r.rngsubdiff::oid, 0)::regproc
                )
            )
            FROM pg_range r
            WHERE r.rngtypid = y.oid
        )
    END
    FROM needed o
    JOIN (
        SELECT b.*, quote_ident(n.nspname) || '.' || quote_ident(b.typname) AS identifier
        FROM pg_type b
        JOIN pg_namespace n ON n.oid = b.typnamespace
    ) y ON o.class = 'pg_type'::regclass AND y.oid = o.id
    JOIN pg_namespace n ON n.oid = y.typnamespace
    LEFT JOIN pg_class c ON c.oid = y.typrelid
    WHERE y.typtype IN ('e', 'd', 'r') OR c.relkind = 'c'
    UNION ALL
    SELECT o.class, o.id, n.nspname, 6, p.proname, json_build_object(
        'kind', 'function',
        'definition', pg_get_functiondef(p.oid),
        'language', l.lanname
    )
    FROM needed o
    JOIN pg_proc p ON o.class = 'pg_proc'::regclass AND p.oid = o.id AND p.prokind <> 'a'
    JOIN pg_namespace n ON n.oid = p.pronamespace
    JOIN pg_language l ON l.oid = p.prolang
)
SELECT json_build_object(
    'edges', ARRAY(
        SELECT json_build_array(
            json_build_array(e.from_class::int8, e.from_id::int8),
            json_build_array(e.class::int8, e.id::int8)
        )
        FROM edge e
    ),
    'objects', ARRAY(
        SELECT json_build_object(
            'node', json_build_array(o.class::int8, o.id::int8),
            'schema', quote_ident(o.nspname),
            'definition', o.definition
        )
        FROM object o
        ORDER BY o.position, o.name, o.nspname, o.definition::text
    )
)::text";

pub const PG_CLASS: u32 = 1259;

pub type Node = (u32, u32);

#[derive(Deserialize)]
struct Details {
    oid: u32,
    kind: char,
    schema: String,
    comment_text: Option<String>,
    columns: Vec<ColumnDetails>,
    constraints: Vec<ConstraintDetails>,
    indexes: Vec<IndexDetails>,
    foreign_keys: Vec<ForeignKeyDetails>,
    referenced_by: Vec<ReferenceDetails>,
    triggers: Vec<TriggerDetails>,
    partitions: Vec<PartitionDetails>,
}

#[derive(Deserialize)]
struct ColumnDetails {
    default: Option<String>,
    collation_name: Option<String>,
    identity_mode: String,
}

#[derive(Deserialize)]
struct ConstraintDetails {
    name: String,
    kind: String,
    definition: String,
}

#[derive(Deserialize)]
struct IndexDetails {
    name: String,
    columns: Vec<String>,
    unique: bool,
    primary: bool,
    method: String,
    definition: String,
}

#[derive(Deserialize)]
struct ForeignKeyDetails {
    name: String,
    columns: Vec<String>,
    referenced_schema: String,
    referenced_table: String,
    referenced_columns: Vec<String>,
    on_update: String,
    on_delete: String,
}

#[derive(Deserialize)]
struct ReferenceDetails {
    schema: String,
    table: String,
    name: String,
    columns: Vec<String>,
    referenced_columns: Vec<String>,
}

#[derive(Deserialize)]
struct TriggerDetails {
    name: String,
    definition: String,
}

#[derive(Deserialize)]
struct PartitionDetails {
    name: String,
    schema: String,
    direct: bool,
}

#[derive(Deserialize)]
struct Requirements {
    edges: Vec<(Node, Node)>,
    objects: Vec<Object>,
}

#[derive(Deserialize)]
pub struct Object {
    pub node: Node,
    pub schema: Option<String>,
    pub definition: ddl::Dependency,
}

pub struct Loaded {
    pub oid: u32,
    pub structure: Structure,
    pub relation: ddl::Relation,
}

pub async fn read(client: &Client, table: TablePath<'_>) -> Result<Structure, AppError> {
    Ok(load(client, table).await?.structure)
}

pub async fn load(client: &Client, table: TablePath<'_>) -> Result<Loaded, AppError> {
    execute(client, QUALIFY_NAMES).await?;
    let answer = query(
        client,
        RELATION,
        &[(&table.schema, Type::TEXT), (&table.table, Type::TEXT)],
    )
    .await?
    .ok_or(ErrorCode::TableNotFound)?;
    let details: Details = parse(&answer)?;
    let relation: ddl::Relation = parse(&answer)?;
    execute(client, USUAL_NAMES).await?;
    let requirements = requirements(client, &[(PG_CLASS, details.oid)]).await?;
    let columns = column::columns(client, details.oid).await?;

    let (dependency_schemas, dependencies): (Vec<_>, Vec<_>) = requirements
        .into_iter()
        .map(|object| (object.schema, object.definition))
        .filter(|(_, object)| !relation.needs_other_tables() || object.is_repeatable())
        .unzip();
    let schemas: BTreeSet<_> = dependency_schemas
        .into_iter()
        .flatten()
        .chain(details.partitions.iter().map(|part| part.schema.clone()))
        .chain([details.schema])
        .filter(|name| name != "public")
        .collect();
    let create_sql = ddl::script(&relation, &schemas, &dependencies);

    let structure = Structure {
        kind: table_kind(details.kind as u8 as i8),
        comment: details.comment_text,
        columns: columns
            .into_iter()
            .zip(details.columns)
            .map(|(column, details)| StructureColumn {
                column: column.column,
                default: details.default,
                collation: details.collation_name,
                identity: match details.identity_mode.as_str() {
                    "a" => Some(Identity::Always),
                    "d" => Some(Identity::ByDefault),
                    _ => None,
                },
            })
            .collect(),
        indexes: details
            .indexes
            .into_iter()
            .map(|index| TableIndex {
                name: index.name,
                columns: index.columns,
                unique: index.unique,
                primary: index.primary,
                method: index.method,
                definition: index.definition,
            })
            .collect(),
        foreign_keys: details
            .foreign_keys
            .into_iter()
            .map(|key| ForeignKey {
                name: key.name,
                columns: key.columns,
                referenced_schema: key.referenced_schema,
                referenced_table: key.referenced_table,
                referenced_columns: key.referenced_columns,
                on_update: key.on_update,
                on_delete: key.on_delete,
            })
            .collect(),
        referenced_by: details
            .referenced_by
            .into_iter()
            .map(|key| TableReference {
                schema: key.schema,
                table: key.table,
                name: key.name,
                columns: key.columns,
                referenced_columns: key.referenced_columns,
            })
            .collect(),
        checks: details
            .constraints
            .into_iter()
            .filter(|constraint| constraint.kind == "c")
            .map(|check| TableCheck {
                name: check.name,
                definition: check.definition,
            })
            .collect(),
        triggers: details
            .triggers
            .into_iter()
            .map(|trigger| TableTrigger {
                name: trigger.name,
                definition: trigger.definition,
            })
            .collect(),
        partitions: details
            .partitions
            .into_iter()
            .filter(|partition| partition.direct)
            .map(|partition| partition.name)
            .collect(),
        partition_key: relation.partition_key.clone(),
        view_definition: relation.view_definition.clone(),
        create_sql,
    };
    Ok(Loaded {
        oid: details.oid,
        structure,
        relation,
    })
}

pub async fn requirements(client: &Client, roots: &[Node]) -> Result<Vec<Object>, AppError> {
    let (classes, ids): (Vec<_>, Vec<_>) = roots.iter().copied().unzip();
    execute(client, QUALIFY_NAMES).await?;
    let answer = query(
        client,
        DEPENDENCIES,
        &[(&classes, Type::OID_ARRAY), (&ids, Type::OID_ARRAY)],
    )
    .await?
    .ok_or(ErrorCode::Unexpected)?;
    execute(client, USUAL_NAMES).await?;
    Ok(in_creation_order(parse(&answer)?))
}

async fn execute(client: &Client, statement: &str) -> Result<(), AppError> {
    client
        .batch_execute(statement)
        .await
        .map_err(|error| while_querying(&error))
}

async fn query(
    client: &Client,
    statement: &str,
    params: &[(&(dyn ToSql + Sync), Type)],
) -> Result<Option<String>, AppError> {
    let row = client
        .query_typed_opt(statement, params)
        .await
        .map_err(|error| while_querying(&error))?;
    Ok(row.map(|row| row.get(0)))
}

fn parse<T: DeserializeOwned>(answer: &str) -> Result<T, AppError> {
    serde_json::from_str(answer)
        .map_err(|error| AppError::with_message(ErrorCode::Unexpected, error.to_string()))
}

fn in_creation_order(requirements: Requirements) -> Vec<Object> {
    let mut targets: HashMap<Node, Vec<Node>> = HashMap::new();
    for (from, to) in requirements.edges {
        targets.entry(from).or_default().push(to);
    }
    let mut objects = requirements.objects;
    let nodes: HashSet<_> = objects.iter().map(|object| object.node).collect();
    objects.sort_by_cached_key(|object| {
        let mut reached = HashSet::new();
        let mut pending = vec![object.node];
        while let Some(node) = pending.pop() {
            if reached.insert(node) {
                pending.extend(targets.get(&node).into_iter().flatten());
            }
        }
        reached.intersection(&nodes).count()
    });
    objects
}
