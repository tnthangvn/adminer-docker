use ig_core::{
    AppError, Database, DatabaseCollation, DatabaseDraft, DatabaseEncoding, DatabaseOptions,
    ErrorCode,
};
use mysql_async::Error;

use super::{delete::EXISTS, errors::while_querying, pool::Connection, value::quote};

const MAX_NAME_CHARACTERS: usize = 64;
const DEFAULTS: &str = "\
SELECT @@character_set_server, @@collation_server, @@lower_case_table_names <> 0";
const NAMES: &str = "SELECT SCHEMA_NAME FROM information_schema.SCHEMATA ORDER BY SCHEMA_NAME";
const ENCODINGS: &str = "\
SELECT CHARACTER_SET_NAME, DEFAULT_COLLATE_NAME FROM information_schema.CHARACTER_SETS
ORDER BY CHARACTER_SET_NAME";
const CHOSEN_COLLATIONS: &str = "SHOW VARIABLES LIKE 'character\\_set\\_collations'";
const COLLATIONS: &str = "SELECT * FROM information_schema.COLLATION_CHARACTER_SET_APPLICABILITY";
const EXISTS_ALREADY: u16 = 1007;
const DENIED: u16 = 1044;
const NEEDS_PRIVILEGE: u16 = 1227;
const WRONG_NAME: u16 = 1102;
const TOO_LONG_NAME: u16 = 1059;
const COLLATION_MISMATCH: u16 = 1253;
const UNKNOWN_CHARACTER_SET: u16 = 1115;
const UNKNOWN_COLLATION: u16 = 1273;

pub async fn options(client: &mut Connection) -> Result<DatabaseOptions, AppError> {
    let defaults = client.query::<3>(DEFAULTS, Vec::new()).await?;
    let [encoding, collation, ignores_case] =
        defaults.into_iter().next().ok_or(ErrorCode::Unexpected)?;
    let names = client.query::<1>(NAMES, Vec::new()).await?;
    let chosen = client.show(CHOSEN_COLLATIONS).await?;
    let chosen = chosen.get("value").cloned().unwrap_or_default();
    let encodings = client.query::<2>(ENCODINGS, Vec::new()).await?;
    let encodings = encodings.into_iter().filter_map(|[name, collation]| {
        let name = name?;
        Some(DatabaseEncoding {
            default_collation: chosen_collation(&chosen, &name).or(collation),
            name,
        })
    });
    let collations = client.query_named(COLLATIONS, Vec::new()).await?;
    let mut collations: Vec<_> = collations
        .into_iter()
        .filter_map(|mut row| {
            let full_name = row.remove("full_collation_name");
            Some(DatabaseCollation {
                name: full_name.or_else(|| row.remove("collation_name"))?,
                encoding: row.remove("character_set_name"),
            })
        })
        .collect();
    collations.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(DatabaseOptions {
        names: names.into_iter().flatten().flatten().collect(),
        ignores_case: ignores_case.as_deref() == Some("1"),
        encodings: encodings.collect(),
        default_encoding: encoding.unwrap_or_default(),
        collations,
        default_collation: collation.unwrap_or_default(),
        ..DatabaseOptions::default()
    })
}

fn chosen_collation(chosen: &str, encoding: &str) -> Option<String> {
    let mut pairs = chosen.split(',').filter_map(|pair| pair.split_once('='));
    let found = pairs.find(|(name, _)| name.trim() == encoding);
    found.map(|(_, collation)| collation.trim().to_owned())
}

pub fn statement(draft: &DatabaseDraft) -> Result<String, AppError> {
    if draft.owner.is_some() || draft.template.is_some() || draft.ctype.is_some() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let name = &draft.name;
    let is_valid = !name.is_empty()
        && !name.ends_with(' ')
        && name.chars().count() <= MAX_NAME_CHARACTERS
        && name.chars().all(|c| c != '\0' && c.len_utf16() == 1);
    if !is_valid {
        return Err(ErrorCode::DatabaseNameInvalid.into());
    }
    let mut statement = format!("CREATE DATABASE {}", quote(name));
    let parts = [
        ("CHARACTER SET", &draft.encoding),
        ("COLLATE", &draft.collation),
    ];
    for (word, value) in parts {
        if let Some(value) = value {
            if value.is_empty() || !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(ErrorCode::DatabaseLocaleInvalid.into());
            }
            statement.push_str(&format!("\n    {word} {value}"));
        }
    }
    statement.push(';');
    Ok(statement)
}

pub async fn run(
    client: &mut Connection,
    name: &str,
    statement: &str,
) -> Result<Database, AppError> {
    let created = client.try_run(statement).await;
    created.map_err(|error| match refusal_of(&error) {
        Some(code) => AppError {
            code,
            ..while_querying(&error)
        },
        None => while_querying(&error),
    })?;
    let found = client.query::<1>(EXISTS, vec![name.into(), name.into()]);
    let mut saved = found.await?.into_iter().flatten().flatten();
    let saved = saved.find(|saved| saved.to_lowercase() == name.to_lowercase());
    Ok(Database {
        name: saved.unwrap_or_else(|| name.to_owned()),
        is_protected: false,
    })
}

fn refusal_of(error: &Error) -> Option<ErrorCode> {
    let Error::Server(error) = error else {
        return None;
    };
    Some(match error.code {
        EXISTS_ALREADY => ErrorCode::DatabaseExists,
        DENIED | NEEDS_PRIVILEGE => ErrorCode::DatabaseNotPermitted,
        WRONG_NAME | TOO_LONG_NAME => ErrorCode::DatabaseNameInvalid,
        COLLATION_MISMATCH | UNKNOWN_CHARACTER_SET | UNKNOWN_COLLATION => {
            ErrorCode::DatabaseLocaleInvalid
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> DatabaseDraft {
        DatabaseDraft {
            name: name.to_owned(),
            ..DatabaseDraft::default()
        }
    }

    #[test]
    fn writes_only_what_was_chosen() {
        let plain = statement(&named("Bán `hàng`.1")).unwrap();
        assert_eq!(plain, "CREATE DATABASE `Bán ``hàng``.1`;");

        let full = DatabaseDraft {
            encoding: Some("utf8mb4".to_owned()),
            collation: Some("utf8mb4_bin".to_owned()),
            ..named("shop")
        };
        let expected =
            "CREATE DATABASE `shop`\n    CHARACTER SET utf8mb4\n    COLLATE utf8mb4_bin;";
        assert_eq!(statement(&full).unwrap(), expected);
    }

    #[test]
    fn refuses_names_and_values_that_cannot_work() {
        for (name, is_valid) in [
            ("a".repeat(64), true),
            ("đ".repeat(64), true),
            ("đ".repeat(65), false),
            (" a".to_owned(), true),
            ("a ".to_owned(), false),
            (String::new(), false),
            ("a\0b".to_owned(), false),
            ("😀".to_owned(), false),
        ] {
            assert_eq!(statement(&named(&name)).is_ok(), is_valid, "{name:?}");
        }
        for collation in ["", "utf8mb4_bin; DROP DATABASE a", "a b"] {
            let draft = DatabaseDraft {
                collation: Some(collation.to_owned()),
                ..named("shop")
            };
            let refused = statement(&draft).unwrap_err();
            assert_eq!(refused.code, ErrorCode::DatabaseLocaleInvalid);
        }
    }

    #[test]
    fn reads_the_collations_the_server_was_told_to_use() {
        let chosen = "utf8mb3=utf8mb3_uca1400_ai_ci,utf8mb4=utf8mb4_uca1400_ai_ci";
        let expected = Some("utf8mb4_uca1400_ai_ci".to_owned());
        assert_eq!(chosen_collation(chosen, "utf8mb4"), expected);
        assert_eq!(chosen_collation(chosen, "latin1"), None);
        assert_eq!(chosen_collation("", "latin1"), None);
    }
}
