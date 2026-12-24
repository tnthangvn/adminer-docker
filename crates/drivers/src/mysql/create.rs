use std::collections::BTreeMap;

use super::value::{quote, unquote};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Clause {
    Charset,
    Collation,
    Generated,
    Nullability,
    Default,
    OnUpdate,
    AutoIncrement,
    Other,
    Comment,
    Check,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub type_name: String,
    pub clauses: BTreeMap<Clause, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexPart {
    pub name: String,
    pub is_column: bool,
    pub options: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Index {
    pub kind: String,
    pub name: String,
    pub parts: Vec<IndexPart>,
    pub rest: String,
    pub definition: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignKey {
    pub name: String,
    pub columns: Vec<String>,
    pub referenced_database: Option<String>,
    pub referenced_table: String,
    pub referenced_columns: Vec<String>,
    pub on_update: String,
    pub on_delete: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreateTable {
    pub columns: Vec<Column>,
    pub indexes: Vec<Index>,
    pub foreign_keys: Vec<ForeignKey>,
    pub checks: Vec<(String, String)>,
}

impl Column {
    pub fn definition(&self) -> String {
        let mut definition = format!("{} {}", quote(&self.name), self.type_name);
        for clause in self.clauses.values() {
            definition.push(' ');
            definition.push_str(clause);
        }
        definition
    }

    pub fn default(&self) -> Option<&str> {
        let default = self.clauses.get(&Clause::Default)?;
        let sql = default.strip_prefix("DEFAULT ")?;
        (sql != "NULL").then_some(sql)
    }
}

impl Index {
    pub fn is_primary(&self) -> bool {
        self.kind == "PRIMARY"
    }

    pub fn is_unique(&self) -> bool {
        self.is_primary() || self.kind == "UNIQUE"
    }

    pub fn method(&self) -> String {
        let using = self.rest.strip_prefix("USING ");
        let named = using.and_then(|rest| rest.split(' ').next());
        let method = match self.kind.as_str() {
            "FULLTEXT" | "SPATIAL" | "VECTOR" => &self.kind,
            _ => named.unwrap_or("BTREE"),
        };
        method.to_ascii_lowercase()
    }
}

const SOURCE_WORDS: [&str; 6] = [
    "from",
    "join",
    "straight_join",
    "nextval",
    "lastval",
    "setval",
];

pub fn tokens(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let (token, after) = rest.split_at(token_length(rest));
        tokens.push(token);
        rest = after.trim_start();
    }
    tokens
}

fn token_length(text: &str) -> usize {
    let bytes = text.as_bytes();
    match bytes[0] {
        quote @ (b'\'' | b'"' | b'`') => {
            let mut index = 1;
            while index < bytes.len() {
                if bytes[index] == b'\\' && quote != b'`' {
                    index += 2;
                } else if bytes[index] != quote {
                    index += 1;
                } else if bytes.get(index + 1) == Some(&quote) {
                    index += 2;
                } else {
                    return index + 1;
                }
            }
            text.len()
        }
        b'(' => {
            let mut index = 1;
            while index < bytes.len() && bytes[index] != b')' {
                index += token_length(&text[index..]);
            }
            text.len().min(index + 1)
        }
        b'/' if bytes.get(1) == Some(&b'*') => {
            text.find("*/").map_or(text.len(), |index| index + 2)
        }
        b',' | b')' => 1,
        byte if byte.is_ascii_whitespace() => 1,
        _ => {
            let is_end = |c: char| c.is_ascii_whitespace() || "'\"`(),".contains(c);
            let first = text.chars().next().map_or(1, char::len_utf8);
            text[first..].find(is_end).map_or(text.len(), |i| i + first)
        }
    }
}

pub fn list(group: &str) -> Vec<&str> {
    let inner = group.strip_prefix('(').unwrap_or(group);
    let inner = inner.strip_suffix(')').unwrap_or(inner);
    let mut items = Vec::new();
    let (mut start, mut index) = (0, 0);
    while index < inner.len() {
        let length = token_length(&inner[index..]);
        if &inner[index..index + length] == "," {
            items.push(inner[start..index].trim());
            start = index + 1;
        }
        index += length;
    }
    items.push(inner[start..].trim());
    items
}

fn names(group: &str) -> Vec<String> {
    list(group).into_iter().map(unquote).collect()
}

pub fn parse(statement: &str) -> Option<CreateTable> {
    let body = tokens(statement)
        .into_iter()
        .find(|token| token.starts_with('('))?;
    let mut table = CreateTable::default();
    for item in list(body) {
        let words = tokens(item);
        match words.as_slice() {
            [name, ..] if name.starts_with('`') => table.columns.push(column(item, &words)),
            [
                "CONSTRAINT",
                name,
                "FOREIGN",
                "KEY",
                columns,
                "REFERENCES",
                rest @ ..,
            ] => {
                table.foreign_keys.push(foreign_key(name, columns, rest)?);
            }
            ["CONSTRAINT", name, "CHECK", ..] => {
                let start = item.find("CHECK (")?;
                table.checks.push((unquote(name), item[start..].to_owned()));
            }
            _ => table.indexes.extend(index(item, &words)),
        }
    }
    Some(table)
}

pub fn foreign_key_definition<'a>(statement: &'a str, name: &str) -> Option<&'a str> {
    let body = tokens(statement)
        .into_iter()
        .find(|token| token.starts_with('('))?;
    list(body).into_iter().find(|item| {
        let words = tokens(item);
        matches!(words.as_slice(), ["CONSTRAINT", key, "FOREIGN", ..] if unquote(key) == name)
    })
}

fn column(item: &str, words: &[&str]) -> Column {
    let mut starts = Vec::new();
    let mut takes_next = false;
    for &word in &words[1..] {
        let clause = if takes_next { None } else { clause_of(word) };
        takes_next = clause.is_some() && matches!(word, "NOT" | "DEFAULT");
        starts.extend(clause.map(|clause| (clause, offset(item, word))));
    }
    let name = words[0];
    let first = starts.first().map_or(item.len(), |(_, start)| *start);
    let mut clauses: BTreeMap<Clause, String> = BTreeMap::new();
    for (index, (clause, start)) in starts.iter().enumerate() {
        let end = starts.get(index + 1).map_or(item.len(), |(_, end)| *end);
        let text = clauses.entry(*clause).or_default();
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(item[*start..end].trim());
    }
    Column {
        name: unquote(name),
        type_name: item[name.len()..first].trim().to_owned(),
        clauses,
    }
}

fn offset(text: &str, part: &str) -> usize {
    part.as_ptr() as usize - text.as_ptr() as usize
}

fn clause_of(word: &str) -> Option<Clause> {
    Some(match word {
        "CHARACTER" => Clause::Charset,
        "COLLATE" => Clause::Collation,
        "GENERATED" => Clause::Generated,
        "NOT" | "NULL" => Clause::Nullability,
        "DEFAULT" => Clause::Default,
        "ON" => Clause::OnUpdate,
        "AUTO_INCREMENT" => Clause::AutoIncrement,
        "COMMENT" => Clause::Comment,
        "CHECK" => Clause::Check,
        "INVISIBLE" | "WITHOUT" => Clause::Other,
        word if word.starts_with("/*") => Clause::Other,
        _ => return None,
    })
}

fn index(item: &str, words: &[&str]) -> Option<Index> {
    let key = words.iter().position(|word| *word == "KEY")?;
    let group = words.iter().position(|word| word.starts_with('('))?;
    let parts = list(words[group]).into_iter().map(|part| {
        let first = tokens(part).first().copied().unwrap_or_default();
        IndexPart {
            name: unquote(first),
            is_column: first.starts_with('`'),
            options: part[first.len()..].to_owned(),
        }
    });
    let kind = if key == 0 { "" } else { words[0] };
    Some(Index {
        kind: kind.to_owned(),
        name: match words.get(key + 1) {
            Some(name) if name.starts_with('`') => unquote(name),
            _ => kind.to_owned(),
        },
        parts: parts.collect(),
        rest: item[offset(item, words[group]) + words[group].len()..]
            .trim()
            .to_owned(),
        definition: item.to_owned(),
    })
}

fn foreign_key(name: &str, columns: &str, words: &[&str]) -> Option<ForeignKey> {
    let (database, table, words) = match words {
        [database, ".", table, rest @ ..] => (Some(unquote(database)), table, rest),
        [table, rest @ ..] => (None, table, rest),
        [] => return None,
    };
    let (referenced, actions) = words.split_first()?;
    let action = |event: &str| {
        let start = actions.windows(2).position(|pair| pair == ["ON", event]);
        let words = start.map_or(&[][..], |start| &actions[start + 2..]);
        let words: Vec<_> = words
            .iter()
            .copied()
            .take_while(|word| *word != "ON")
            .collect();
        if words.is_empty() {
            "NO ACTION".to_owned()
        } else {
            words.join(" ")
        }
    };
    Some(ForeignKey {
        name: unquote(name),
        columns: names(columns),
        referenced_database: database,
        referenced_table: unquote(table),
        referenced_columns: names(referenced),
        on_update: action("UPDATE"),
        on_delete: action("DELETE"),
    })
}

pub fn without_definer(statement: &str) -> String {
    let Some(start) = statement.find(" DEFINER=") else {
        return statement.to_owned();
    };
    let words = tokens(&statement[start..]);
    let length = match words.as_slice() {
        ["DEFINER=", user, "@", host, ..] => " DEFINER=@".len() + user.len() + host.len(),
        ["DEFINER=", role, ..] => " DEFINER=".len() + role.len(),
        _ => return statement.to_owned(),
    };
    format!("{}{}", &statement[..start], &statement[start + length..])
}

pub fn localize(statement: &str, database: &str) -> (String, Vec<String>) {
    let prefix = format!("{}.", quote(database));
    let mut text = String::with_capacity(statement.len());
    let mut sources = Vec::new();
    let mut word = "";
    let mut rest = statement;
    while let Some(first) = rest.chars().next() {
        if first == '`' {
            let mut length = token_length(rest);
            let mut parts = 1;
            while rest[length..].starts_with(".`") {
                length += 1 + token_length(&rest[length + 1..]);
                parts += 1;
            }
            let (mut chain, after) = rest.split_at(length);
            let is_source = SOURCE_WORDS.contains(&word.to_ascii_lowercase().as_str());
            let is_path = parts == 3 || is_source || after.starts_with('(');
            if let Some(local) = chain.strip_prefix(&prefix).filter(|_| is_path) {
                chain = local;
                parts -= 1;
            }
            if is_source && parts == 1 {
                sources.push(unquote(chain));
            }
            text.push_str(chain);
            word = "";
            rest = after;
            continue;
        }
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let length = match first {
            '\'' | '"' => token_length(rest),
            _ if is_word(first) => rest.find(|c| !is_word(c)).unwrap_or(rest.len()),
            _ => first.len_utf8(),
        };
        let (token, after) = rest.split_at(length);
        if !first.is_whitespace() && first != '(' {
            word = token;
        }
        text.push_str(token);
        rest = after;
    }
    (text, sources)
}

pub fn with_renamed(sql: &str, old: &str, new: &str) -> String {
    let (old, new) = (quote(old), quote(new));
    let mut text = String::with_capacity(sql.len());
    let mut rest = sql;
    while let Some(first) = rest.chars().next() {
        let length = match first {
            '\'' | '"' | '`' => token_length(rest),
            _ => first.len_utf8(),
        };
        let (token, after) = rest.split_at(length);
        text.push_str(if token == old { &new } else { token });
        rest = after;
    }
    text
}

pub fn view_query(statement: &str) -> Option<&str> {
    let mut index = 0;
    while index < statement.len() {
        let length = token_length(&statement[index..]);
        if &statement[index..index + length] == "AS" {
            return Some(statement[index + length..].trim());
        }
        index += length;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_objects_without_their_database() {
        let localized = |sql| localize(sql, "a b");
        let cases = [
            (
                "select `a b`.`t`.`x` AS `x`,`a b`.`f`(`t`.`x`) from (`a b`.`t` join `o`.`u`)",
                "select `t`.`x` AS `x`,`f`(`t`.`x`) from (`t` join `o`.`u`)",
                vec!["t"],
            ),
            (
                "select sum(`a b`.`x`),'from `a b`.`t`' from `v` `a b` JOIN (`w`)",
                "select sum(`a b`.`x`),'from `a b`.`t`' from `v` `a b` JOIN (`w`)",
                vec!["v", "w"],
            ),
            (
                "`id` int DEFAULT nextval(`a b`.`s``q`), `x` int",
                "`id` int DEFAULT nextval(`s``q`), `x` int",
                vec!["s`q"],
            ),
        ];

        for (sql, expected, sources) in cases {
            assert_eq!(
                localized(sql),
                (
                    expected.to_owned(),
                    sources.into_iter().map(str::to_owned).collect()
                )
            );
        }
    }

    const TABLE: &str = r"CREATE TABLE `t (x` (
  `id` bigint(20) unsigned NOT NULL AUTO_INCREMENT,
  `we``ird, (x` varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL DEFAULT 'it''s, \\ NOT\'' COMMENT 'c''1, (\\',
  `at` datetime(3) DEFAULT current_timestamp(3) ON UPDATE current_timestamp(3),
  `ts` timestamp NULL DEFAULT NULL,
  `bi` bit(9) DEFAULT b'101',
  `u` char(36) DEFAULT (uuid()),
  `g` int GENERATED ALWAYS AS ((`n` + 1)) VIRTUAL,
  `inv` enum('a','b,') DEFAULT NULL /*!80023 INVISIBLE */,
  `j` longtext DEFAULT NULL CHECK (json_valid(`j`)),
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq` (`g`,`ts` DESC) USING HASH,
  KEY `pre` (`we``ird, (x`(5)) COMMENT 'i,x',
  KEY `ex` ((lower(`u`))),
  FULLTEXT KEY `ft` (`j`),
  CONSTRAINT `f,k` FOREIGN KEY (`bi`,`at`) REFERENCES `other db`.`p` (`a`,`b`) ON DELETE CASCADE ON UPDATE SET NULL,
  CONSTRAINT `f2` FOREIGN KEY (`bi`) REFERENCES `p` (`a`),
  CONSTRAINT `ck` CHECK (((`n` > 0) and (`e` <> _utf8mb4'x\'y')))
) ENGINE=InnoDB COMMENT='('";

    #[test]
    fn reads_and_writes_back_every_column() {
        let table = parse(TABLE).unwrap();
        let lines: Vec<_> = TABLE.lines().skip(1).take(table.columns.len()).collect();

        assert_eq!(table.columns.len(), 9);
        for (column, line) in table.columns.iter().zip(lines) {
            assert_eq!(column.definition(), line.trim().trim_end_matches(','));
        }
        let defaults: Vec<_> = table.columns.iter().map(Column::default).collect();
        assert_eq!(
            defaults,
            [
                None,
                Some(r"'it''s, \\ NOT\''"),
                Some("current_timestamp(3)"),
                None,
                Some("b'101'"),
                Some("(uuid())"),
                None,
                None,
                None
            ]
        );
        assert_eq!(table.columns[0].type_name, "bigint(20) unsigned");
        assert_eq!(table.columns[7].type_name, "enum('a','b,')");
    }

    #[test]
    fn reads_indexes_and_constraints() {
        let table = parse(TABLE).unwrap();
        let indexes: Vec<_> = table
            .indexes
            .iter()
            .map(|index| {
                let parts: Vec<_> = index
                    .parts
                    .iter()
                    .map(|part| format!("{}|{}", part.name, part.options))
                    .collect();
                (
                    index.kind.as_str(),
                    index.name.as_str(),
                    parts.join(";"),
                    index.method(),
                )
            })
            .collect();

        assert_eq!(
            indexes,
            [
                ("PRIMARY", "PRIMARY", "id|".into(), "btree".into()),
                ("UNIQUE", "uq", "g|;ts| DESC".into(), "hash".into()),
                ("", "pre", "we`ird, (x|(5)".into(), "btree".into()),
                ("", "ex", "(lower(`u`))|".into(), "btree".into()),
                ("FULLTEXT", "ft", "j|".into(), "fulltext".into()),
            ]
        );
        assert_eq!(table.indexes[2].rest, "COMMENT 'i,x'");
        let key = &table.foreign_keys[0];
        assert_eq!(key.name, "f,k");
        assert_eq!(key.columns, ["bi", "at"]);
        assert_eq!(key.referenced_database.as_deref(), Some("other db"));
        assert_eq!(key.referenced_columns, ["a", "b"]);
        assert_eq!((&*key.on_delete, &*key.on_update), ("CASCADE", "SET NULL"));
        assert_eq!(table.foreign_keys[1].on_delete, "NO ACTION");
        assert_eq!(
            table.checks,
            [(
                "ck".to_owned(),
                r"CHECK (((`n` > 0) and (`e` <> _utf8mb4'x\'y')))".to_owned()
            )]
        );
    }

    #[test]
    fn renames_a_column_in_an_expression() {
        assert_eq!(
            with_renamed(
                "CHECK (`a``b` > 0 and `a` <> '`a``b`' or f(`ê`))",
                "a`b",
                "c`"
            ),
            "CHECK (`c``` > 0 and `a` <> '`a``b`' or f(`ê`))"
        );
    }

    #[test]
    fn finds_the_definition_of_a_foreign_key() {
        assert_eq!(
            foreign_key_definition(TABLE, "f2"),
            Some("CONSTRAINT `f2` FOREIGN KEY (`bi`) REFERENCES `p` (`a`)")
        );
        assert_eq!(foreign_key_definition(TABLE, "ck"), None);
    }

    #[test]
    fn reads_a_view() {
        let statement = "CREATE ALGORITHM=UNDEFINED DEFINER=`ro AS ot`@`%` SQL SECURITY DEFINER \
            VIEW `v AS` AS select 1 AS `x`";

        assert_eq!(
            without_definer(statement),
            "CREATE ALGORITHM=UNDEFINED SQL SECURITY DEFINER VIEW `v AS` AS select 1 AS `x`"
        );
        assert_eq!(view_query(statement), Some("select 1 AS `x`"));
    }
}
