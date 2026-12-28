use ig_core::{
    AppError, DatabaseCollation, DatabaseDraft, DatabaseEncoding, DatabaseOptions,
    DatabaseTemplate, ErrorCode,
};
use tokio_postgres::{Client, Error, Row, error::SqlState, types::Type};

use super::{
    TEMPLATE_DATABASE,
    alter::{literal, quote},
    browse::collect,
    errors::{describe, while_querying},
};

const BARE_TEMPLATE: &str = "template0";
const MAX_NAME_BYTES: usize = 63;
const LIBC: &str = "c";

const NAMES: &str = "SELECT datname::text FROM pg_database ORDER BY datname";
const OWNERS: &str = "\
SELECT rolname::text, rolname = current_user FROM pg_roles
WHERE rolname = current_user OR rolname !~ '^pg_' AND pg_has_role(oid, 'MEMBER')
ORDER BY rolname";
const TEMPLATES: &str = "\
SELECT d.datname::text, pg_encoding_to_char(d.encoding)::text, d.datctype::text,
    CASE to_jsonb(d) ->> 'datlocprovider'
        WHEN 'i' THEN
            coalesce(to_jsonb(d) ->> 'datlocale', to_jsonb(d) ->> 'daticulocale') || ' (ICU)'
        WHEN 'b' THEN (to_jsonb(d) ->> 'datlocale') || ' (builtin)'
        ELSE d.datcollate::text
    END
FROM pg_database d
WHERE d.datconnlimit <> -2 AND (d.datistemplate OR pg_has_role(d.datdba, 'MEMBER'))
ORDER BY d.datname NOT IN ('template0', 'template1'), d.datname";
const ENCODINGS: &str = "\
SELECT name FROM (
    SELECT pg_encoding_to_char(id)::text AS name
    FROM generate_series(0, pg_char_to_encoding('SJIS') - 1) id
) encoding
WHERE name <> '' ORDER BY name";
const COLLATIONS: &str = "\
SELECT DISTINCT locale, CASE WHEN collencoding >= 0 THEN pg_encoding_to_char(collencoding)::text END
FROM pg_collation, LATERAL (VALUES (collcollate::text), (collctype::text)) used (locale)
WHERE collprovider = 'c' AND locale <> ''
ORDER BY 1, 2";
const PROVIDER: &str = "\
SELECT coalesce(to_jsonb(d) ->> 'datlocprovider', 'c') FROM pg_database d WHERE d.datname::text = $1";

pub async fn options(client: &Client) -> Result<DatabaseOptions, AppError> {
    let names = read(client, NAMES, |row| row.try_get(0)).await?;
    let roles: Vec<(String, bool)> =
        read(client, OWNERS, |row| Ok((row.try_get(0)?, row.try_get(1)?))).await?;
    let templates = read(client, TEMPLATES, |row| {
        Ok(DatabaseTemplate {
            name: row.try_get(0)?,
            encoding: row.try_get(1)?,
            ctype: row.try_get(2)?,
            collation: row.try_get(3)?,
        })
    });
    let templates = templates.await?;
    let encodings = read(client, ENCODINGS, |row| {
        Ok(DatabaseEncoding {
            name: row.try_get(0)?,
            default_collation: None,
        })
    });
    let encodings = encodings.await?;
    let collations = read(client, COLLATIONS, |row| {
        Ok(DatabaseCollation {
            name: row.try_get(0)?,
            encoding: row.try_get(1)?,
        })
    });
    let collations = collations.await?;
    let default = templates
        .iter()
        .find(|template| template.name == TEMPLATE_DATABASE);
    Ok(DatabaseOptions {
        names,
        ignores_case: false,
        default_owner: roles
            .iter()
            .find(|(_, is_current)| *is_current)
            .map(|(name, _)| name.clone()),
        owners: roles.into_iter().map(|(name, _)| name).collect(),
        default_template: default.map(|template| template.name.clone()),
        default_encoding: default.map_or_else(String::new, |found| found.encoding.clone()),
        default_collation: default.map_or_else(String::new, |found| found.collation.clone()),
        templates,
        encodings,
        collations,
    })
}

async fn read<T>(
    client: &Client,
    query: &str,
    convert: impl Fn(&Row) -> Result<T, Error>,
) -> Result<Vec<T>, AppError> {
    let rows = client.query_typed(query, &[]).await;
    collect(&rows.map_err(|error| while_querying(&error))?, convert)
}

pub fn check_name(name: &str) -> Result<(), AppError> {
    if name.is_empty() || name.contains('\0') || name.len() > MAX_NAME_BYTES {
        return Err(ErrorCode::DatabaseNameInvalid.into());
    }
    Ok(())
}

pub fn changes_locale(draft: &DatabaseDraft) -> bool {
    draft.encoding.is_some() || sets_libc_locale(draft)
}

fn sets_libc_locale(draft: &DatabaseDraft) -> bool {
    draft.collation.is_some() || draft.ctype.is_some()
}

pub fn template_of(draft: &DatabaseDraft) -> &str {
    match &draft.template {
        Some(template) => template,
        None if changes_locale(draft) => BARE_TEMPLATE,
        None => TEMPLATE_DATABASE,
    }
}

pub async fn statement(client: &Client, draft: &DatabaseDraft) -> Result<String, AppError> {
    if !sets_libc_locale(draft) {
        return Ok(write(draft, false));
    }
    let rows = client
        .query_typed(PROVIDER, &[(&template_of(draft), Type::TEXT)])
        .await
        .map_err(|error| while_querying(&error))?;
    let providers = collect(&rows, |row| row.try_get::<_, String>(0))?;
    let has_other_provider = providers.first().is_some_and(|provider| provider != LIBC);
    Ok(write(draft, has_other_provider))
}

pub fn write(draft: &DatabaseDraft, names_provider: bool) -> String {
    let template = (draft.template.is_some() || changes_locale(draft)).then(|| template_of(draft));
    let text = |value: &Option<String>| value.as_deref().map(literal);
    let parts = [
        ("OWNER", draft.owner.as_deref().map(quote)),
        ("TEMPLATE", template.map(quote)),
        ("ENCODING", text(&draft.encoding)),
        ("LOCALE_PROVIDER", names_provider.then(|| "libc".to_owned())),
        ("LC_COLLATE", text(&draft.collation)),
        ("LC_CTYPE", text(&draft.ctype)),
    ];
    let mut statement = format!("CREATE DATABASE {}", quote(&draft.name));
    for (word, value) in parts {
        if let Some(value) = value {
            statement.push_str(&format!("\n    {word} {value}"));
        }
    }
    statement.push(';');
    statement
}

pub async fn run(client: &Client, statement: &str) -> Result<(), AppError> {
    client
        .batch_execute(statement)
        .await
        .map_err(|error| match error.code().and_then(refusal_of) {
            Some(code) => AppError::with_message(code, describe(&error)),
            None => while_querying(&error),
        })
}

fn refusal_of(state: &SqlState) -> Option<ErrorCode> {
    Some(match *state {
        SqlState::DUPLICATE_DATABASE | SqlState::UNIQUE_VIOLATION => ErrorCode::DatabaseExists,
        SqlState::INSUFFICIENT_PRIVILEGE => ErrorCode::DatabaseNotPermitted,
        SqlState::OBJECT_IN_USE => ErrorCode::DatabaseTemplateInUse,
        SqlState::INVALID_PARAMETER_VALUE | SqlState::WRONG_OBJECT_TYPE => {
            ErrorCode::DatabaseLocaleInvalid
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    #[test]
    fn writes_only_what_was_chosen() {
        let draft = DatabaseDraft {
            name: "Bán \"hàng\".1".to_owned(),
            ..DatabaseDraft::default()
        };
        let plain = r#"CREATE DATABASE "Bán ""hàng"".1";"#;
        assert_eq!(write(&draft, false), plain);
        assert_eq!(template_of(&draft), "template1");

        let draft = DatabaseDraft {
            name: "shop".to_owned(),
            owner: some("An \"b\""),
            template: some("base"),
            ..DatabaseDraft::default()
        };
        let copied = "CREATE DATABASE \"shop\"\n    OWNER \"An \"\"b\"\"\"\n    TEMPLATE \"base\";";
        assert_eq!(write(&draft, false), copied);
    }

    #[test]
    fn takes_the_bare_template_for_another_encoding_or_locale() {
        let changes = [
            DatabaseDraft {
                encoding: some("LATIN1"),
                ..DatabaseDraft::default()
            },
            DatabaseDraft {
                collation: some("C"),
                ..DatabaseDraft::default()
            },
            DatabaseDraft {
                ctype: some("C"),
                ..DatabaseDraft::default()
            },
        ];
        for draft in changes {
            assert_eq!(template_of(&draft), "template0");
            assert!(write(&draft, false).contains("TEMPLATE \"template0\""));
        }

        let draft = DatabaseDraft {
            name: "shop".to_owned(),
            encoding: some("LATIN1"),
            collation: some("it's"),
            ctype: some("C"),
            ..DatabaseDraft::default()
        };
        let lines = [
            r#"CREATE DATABASE "shop""#,
            r#"    TEMPLATE "template0""#,
            "    ENCODING 'LATIN1'",
            "    LOCALE_PROVIDER libc",
            "    LC_COLLATE 'it''s'",
            "    LC_CTYPE 'C';",
        ];
        assert_eq!(write(&draft, true), lines.join("\n"));
    }

    #[test]
    fn refuses_a_name_the_server_would_cut() {
        for (name, is_valid) in [
            ("a".repeat(63), true),
            ("a".repeat(64), false),
            ("đ".repeat(31), true),
            ("đ".repeat(32), false),
            (" ".to_owned(), true),
            (String::new(), false),
            ("a\0b".to_owned(), false),
        ] {
            assert_eq!(check_name(&name).is_ok(), is_valid, "{name:?}");
        }
    }
}
