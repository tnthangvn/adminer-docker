use std::collections::{BTreeSet, HashSet};

use tokio_postgres::{Error, types::Type};

use super::session::Session;

const CALLED_OR_HIDDEN: &str = r#"
WITH called AS (
    SELECT lower($1 COLLATE "C") AS text, $2::text[]::name[] AS names
)
SELECT NULL
FROM called, pg_proc p
WHERE p.provolatile = 'v' AND (p.proname = ANY(names) OR p.proname ~ '[^a-z0-9_$]'
    AND strpos(text, lower(replace(p.proname, '"', '""') COLLATE "C")) > 0)
UNION ALL
SELECT NULL
FROM called, pg_operator o JOIN pg_proc p ON p.oid = o.oprcode
WHERE p.provolatile = 'v' AND strpos(text, o.oprname) > 0
UNION ALL
SELECT hidden.text
FROM called, pg_class c
CROSS JOIN LATERAL (
    SELECT pg_get_viewdef(c.oid) WHERE c.relkind = 'v'
    UNION ALL
    SELECT pg_get_expr(p.polqual, p.polrelid) FROM pg_policy p
    WHERE p.polrelid = c.oid AND p.polqual IS NOT NULL
) hidden (text)
WHERE (c.relkind = 'v' OR c.relrowsecurity)
    AND (c.relname = ANY(names) OR c.relname ~ '[^a-z0-9_$]'
        AND strpos(called.text, lower(replace(c.relname, '"', '""') COLLATE "C")) > 0)"#;

pub async fn may_write_or_lock(session: &Session, sql: &str) -> Result<bool, Error> {
    if sql.to_ascii_lowercase().contains("u&\"") {
        return Ok(true);
    }
    let mut seen = HashSet::new();
    let mut text = sql.to_owned();
    while !text.is_empty() {
        let names = names_in(&text);
        let has = |word: &str| names.iter().any(|name| name == word);
        if has("for") && (has("update") || has("share")) {
            return Ok(true);
        }
        let params = [(&text as _, Type::TEXT), (&names as _, Type::TEXT_ARRAY)];
        let rows = session.query_typed(CALLED_OR_HIDDEN, &params).await?;
        text.clear();
        for row in rows {
            let Some(hidden) = row.try_get::<_, Option<String>>(0)? else {
                return Ok(true);
            };
            if seen.insert(hidden.clone()) {
                text.push_str(&hidden);
                text.push('\n');
            }
        }
    }
    Ok(false)
}

fn names_in(text: &str) -> Vec<String> {
    let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '$');
    let names: BTreeSet<_> = text
        .split(|c| !is_part(c))
        .filter(|name| !name.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    names.into_iter().collect()
}
