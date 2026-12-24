use std::collections::HashMap;

use ig_core::AppError;

use super::{create::tokens, pool::Connection, value::unquote};

const ALL: &str = "ALL PRIVILEGES";
const ROUTINE_RIGHTS: [&str; 4] = [
    "EXECUTE",
    "CREATE ROUTINE",
    "ALTER ROUTINE",
    "SHOW CREATE ROUTINE",
];
const GLOBAL_ROUTINE_RIGHTS: [&str; 2] = ["SELECT", "SHOW_ROUTINE"];

#[derive(Default)]
pub struct Grants {
    global: Vec<String>,
    database: HashMap<String, Vec<String>>,
    tables: HashMap<String, Vec<String>>,
}

impl Grants {
    pub async fn read(client: &mut Connection, database: &str) -> Result<Self, AppError> {
        let shown = client.query::<1>("SHOW GRANTS", Vec::new()).await?;
        let lines: Vec<_> = shown.into_iter().flatten().flatten().collect();
        let setting = client.show("SHOW VARIABLES LIKE 'partial_revokes'").await?;
        let has_patterns = setting.get("value").is_none_or(|value| value != "ON");
        Ok(Self::parse(&lines, database, has_patterns))
    }

    fn parse(lines: &[String], database: &str, has_patterns: bool) -> Self {
        let mut grants = Self::default();
        for line in lines {
            grants.add(line, database, has_patterns);
        }
        grants
    }

    fn add(&mut self, line: &str, database: &str, has_patterns: bool) -> Option<()> {
        let words = tokens(line);
        let on = words.iter().position(|word| *word == "ON")?;
        let rights = words[1..on].split(|word| *word == ",");
        let rights: Vec<_> = rights.map(|right| right.join(" ")).collect();
        match &words[on + 1..] {
            ["*.*", ..] => self.global.extend(rights),
            [name, ".*", "FROM", ..] if unquote(name) == database => {
                self.global.retain(|right| !rights.contains(right));
            }
            [name, ".*", "TO", grantee @ ..] => {
                let name = unquote(name);
                let is_match = if has_patterns {
                    matches(&name, database)
                } else {
                    name == database
                };
                if is_match {
                    let end = grantee.iter().position(|word| *word == "WITH");
                    let grantee = grantee[..end.unwrap_or(grantee.len())].concat();
                    let held = self.database.entry(grantee).or_insert(rights.clone());
                    let shared = held.iter().filter(|right| has(&rights, right));
                    let shared = shared.chain(rights.iter().filter(|right| has(held, right)));
                    *held = shared.cloned().collect();
                }
            }
            [name, ".", table, ..] if unquote(name) == database => {
                self.tables
                    .entry(unquote(table))
                    .or_default()
                    .extend(rights);
            }
            _ => {}
        }
        Some(())
    }

    pub fn shows_triggers(&self, table: &str) -> bool {
        let on_table = self.tables.get(table);
        self.allows("TRIGGER") || on_table.is_some_and(|rights| has(rights, "TRIGGER"))
    }

    pub fn shows_events(&self) -> bool {
        self.allows("EVENT")
    }

    pub fn shows_routines(&self) -> bool {
        ROUTINE_RIGHTS.iter().any(|right| self.allows(right))
            || GLOBAL_ROUTINE_RIGHTS
                .iter()
                .any(|right| has(&self.global, right))
    }

    fn allows(&self, right: &str) -> bool {
        has(&self.global, right) || self.database.values().any(|rights| has(rights, right))
    }
}

fn has(rights: &[String], right: &str) -> bool {
    rights.iter().any(|held| held == right || held == ALL)
}

fn matches(pattern: &str, name: &str) -> bool {
    let mut characters = pattern.chars();
    let Some(first) = characters.next() else {
        return name.is_empty();
    };
    let rest = characters.as_str();
    if first == '%' {
        let mut ends = (0..=name.len()).filter_map(|start| name.get(start..));
        return ends.any(|end| matches(rest, end));
    }
    let (expected, rest) = match (first, characters.next()) {
        ('\\', Some(escaped)) => (Some(escaped), characters.as_str()),
        ('_', _) => (None, rest),
        _ => (Some(first), rest),
    };
    let mut left = name.chars();
    let found = left.next();
    found.is_some_and(|found| expected.is_none_or(|expected| expected == found))
        && matches(rest, left.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(lines: &[&str], has_patterns: bool) -> Grants {
        let lines: Vec<_> = lines.iter().map(|&line| line.to_owned()).collect();
        Grants::parse(&lines, "my_shop", has_patterns)
    }

    #[test]
    fn reads_who_sees_triggers() {
        let cases: [(&[&str], bool); 12] = [
            (
                &[
                    "GRANT ALL PRIVILEGES ON `my%`.* TO `a`@`%`",
                    "GRANT TRIGGER ON `my_shop`.* TO `a`@`%`",
                ],
                true,
            ),
            (&["GRANT USAGE ON *.* TO `a`@`%`"], false),
            (&["GRANT SELECT, TRIGGER ON *.* TO `a`@`%`"], true),
            (&["GRANT ALL PRIVILEGES ON *.* TO `a`@`%`"], true),
            (&["GRANT ALL PRIVILEGES ON `my\\_shop`.* TO `a`@`%`"], true),
            (&["GRANT TRIGGER ON `my%`.* TO `a`@`%`"], true),
            (&["GRANT TRIGGER ON `my\\_sho`.* TO `a`@`%`"], false),
            (&["GRANT TRIGGER ON `my_shop`.`item` TO `a`@`%`"], true),
            (&["GRANT TRIGGER ON `my_shop`.`other` TO `a`@`%`"], false),
            (
                &[
                    "GRANT TRIGGER ON `my%`.* TO `a`@`%`",
                    "GRANT SELECT ON `my_shop`.* TO `a`@`%`",
                ],
                false,
            ),
            (
                &[
                    "GRANT TRIGGER ON `my_shop`.* TO `role`",
                    "GRANT SELECT ON `my_shop`.* TO `a`@`%`",
                ],
                true,
            ),
            (
                &[
                    "GRANT SELECT, TRIGGER ON *.* TO `a`@`%`",
                    "REVOKE TRIGGER ON `my_shop`.* FROM `a`@`%`",
                ],
                false,
            ),
        ];

        for (lines, expected) in cases {
            let grants = parse(lines, true);
            assert_eq!(grants.shows_triggers("item"), expected, "{lines:?}");
        }
        let literal = parse(&["GRANT TRIGGER ON `my%`.* TO `a`@`%`"], false);
        assert!(!literal.shows_triggers("item"));
    }

    #[test]
    fn reads_who_sees_routines_and_events() {
        let columns = parse(
            &["GRANT SELECT (`a`, `b`), EXECUTE ON `my_shop`.* TO `a`@`%` WITH GRANT OPTION"],
            true,
        );
        assert!(columns.shows_routines() && !columns.shows_events());
        let reader = parse(&["GRANT SELECT, EVENT ON `my_shop`.* TO `a`@`%`"], true);
        assert!(!reader.shows_routines() && reader.shows_events());
        let everywhere = parse(&["GRANT SELECT ON *.* TO `a`@`%`"], true);
        assert!(everywhere.shows_routines() && !everywhere.shows_events());
    }

    #[test]
    fn matches_names_of_databases() {
        for (pattern, name, expected) in [
            ("a%", "a", true),
            ("%", "", true),
            ("%b%", "abc", true),
            ("%d", "abc", false),
            ("a_c", "abc", true),
            ("a\\_c", "abc", false),
            ("a\\_c", "a_c", true),
            ("ê%", "êà", true),
            ("ab", "a", false),
        ] {
            assert_eq!(matches(pattern, name), expected, "{pattern} {name}");
        }
    }
}
