use std::ops::Range;

use super::value::quote;

const CONSTRAINT_WORDS: [&str; 10] = [
    "CONSTRAINT",
    "PRIMARY",
    "NOT",
    "NULL",
    "UNIQUE",
    "CHECK",
    "DEFAULT",
    "COLLATE",
    "REFERENCES",
    "AS",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub columns: Vec<ColumnDefinition>,
    pub constraints: Vec<Constraint>,
    pub options: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnDefinition {
    pub name: String,
    pub type_name: String,
    pub constraints: Vec<Constraint>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Constraint {
    pub name: Option<String>,
    pub kind: ConstraintKind,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConstraintKind {
    PrimaryKey(KeyDefinition),
    Unique(KeyDefinition),
    ForeignKey(ForeignKeyDefinition),
    Check,
    NotNull,
    Default,
    Collate(String),
    Generated { expression: String },
    Null,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyDefinition {
    pub columns: Vec<String>,
    pub autoincrement: bool,
    pub is_plain: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignKeyDefinition {
    pub columns: Vec<String>,
    pub table: String,
    pub referenced_columns: Vec<String>,
    pub on_update: String,
    pub on_delete: String,
    pub rest: String,
}

impl Definition {
    pub fn parse(sql: &str) -> Option<Self> {
        let mut parser = Parser::new(sql)?;
        let is_table = parser.accept("CREATE") && {
            let _ = parser.accept("TEMP") || parser.accept("TEMPORARY");
            parser.accept("TABLE")
        };
        while is_table && parser.peek()?.text != "(" {
            parser.position += 1;
        }
        if !is_table {
            return None;
        }
        parser.position += 1;
        let mut definition = Self {
            columns: Vec::new(),
            constraints: Vec::new(),
            options: String::new(),
        };
        while !parser.accept(")") {
            if parser.accept(",") {
                continue;
            }
            let starts_constraint = ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN"];
            if starts_constraint.iter().any(|word| parser.is_at(word)) {
                definition.constraints.extend(parser.constraint(None)?);
            } else {
                definition.columns.push(parser.column()?);
            }
        }
        definition.options = parser.rest().to_owned();
        Some(definition)
    }

    pub fn create(&self, name: &str) -> String {
        let columns = self.columns.iter().map(ColumnDefinition::write);
        let constraints = self.constraints.iter().map(Constraint::write);
        let lines: Vec<_> = columns.chain(constraints).collect();
        let options = match self.options.as_str() {
            "" => String::new(),
            options => format!(" {options}"),
        };
        format!(
            "CREATE TABLE {} (\n    {}\n){options};",
            quote(name),
            lines.join(",\n    ")
        )
    }

    pub fn every_constraint(
        &self,
    ) -> impl Iterator<Item = (Option<&ColumnDefinition>, &Constraint)> {
        let of_columns = self.columns.iter().flat_map(|column| {
            column
                .constraints
                .iter()
                .map(move |part| (Some(column), part))
        });
        of_columns.chain(self.constraints.iter().map(|part| (None, part)))
    }

    pub fn foreign_keys(&self) -> impl Iterator<Item = (&Constraint, &ForeignKeyDefinition)> {
        self.every_constraint()
            .filter_map(|(_, constraint)| match &constraint.kind {
                ConstraintKind::ForeignKey(key) => Some((constraint, key)),
                _ => None,
            })
    }

    pub fn primary_key(&self) -> Option<&KeyDefinition> {
        self.every_constraint()
            .find_map(|(_, constraint)| match &constraint.kind {
                ConstraintKind::PrimaryKey(key) => Some(key),
                _ => None,
            })
    }

    pub fn named_constraints(&self, table: &str) -> Vec<(String, &Constraint)> {
        let written: Vec<_> = self
            .every_constraint()
            .filter_map(|(_, constraint)| constraint.name.as_deref())
            .collect();
        let mut named: Vec<(String, &Constraint)> = Vec::new();
        for (column, constraint) in self.every_constraint() {
            let usual = match &constraint.kind {
                ConstraintKind::PrimaryKey(_) => format!("{table}_pkey"),
                ConstraintKind::Unique(key) => format!("{table}_{}_key", key.columns.join("_")),
                ConstraintKind::ForeignKey(key) => {
                    format!("{table}_{}_fkey", key.columns.join("_"))
                }
                ConstraintKind::Check => match column {
                    Some(column) => format!("{table}_{}_check", column.name),
                    None => format!("{table}_check"),
                },
                _ => continue,
            };
            let name = constraint.name.clone().unwrap_or_else(|| {
                free_name(&usual, |name| {
                    written.contains(&name) || named.iter().any(|(taken, _)| taken == name)
                })
            });
            named.push((name, constraint));
        }
        named
    }
}

pub fn free_name(usual: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let mut name = usual.to_owned();
    let mut number = 1;
    while is_taken(&name) {
        name = format!("{usual}{number}");
        number += 1;
    }
    name
}

impl ColumnDefinition {
    pub fn write(&self) -> String {
        let mut text = quote(&self.name);
        for part in [self.type_name.clone()]
            .into_iter()
            .chain(self.constraints.iter().map(Constraint::write))
            .filter(|part| !part.is_empty())
        {
            text.push(' ');
            text.push_str(&part);
        }
        text
    }

    pub fn generated_expression(&self) -> Option<&str> {
        self.constraints.iter().find_map(|part| match &part.kind {
            ConstraintKind::Generated { expression } => Some(expression.as_str()),
            _ => None,
        })
    }

    pub fn collation(&self) -> Option<&str> {
        self.constraints.iter().find_map(|part| match &part.kind {
            ConstraintKind::Collate(name) => Some(name.as_str()),
            _ => None,
        })
    }
}

impl Constraint {
    pub fn write(&self) -> String {
        match &self.name {
            Some(name) => format!("CONSTRAINT {} {}", quote(name), self.text),
            None => self.text.clone(),
        }
    }
}

pub fn is_type_name(text: &str) -> bool {
    if text.is_empty() {
        return true;
    }
    let Some(mut parser) = Parser::new(text) else {
        return false;
    };
    parser.type_name().is_some_and(|name| name == text.trim()) && parser.peek().is_none()
}

pub fn index_columns(sql: &str) -> Option<Vec<String>> {
    let mut parser = Parser::new(sql)?;
    while parser.peek()?.text != "(" {
        parser.position += 1;
    }
    let items = parser.list()?;
    Some(
        items
            .into_iter()
            .map(|item| parser.slice(item).to_owned())
            .collect(),
    )
}

pub fn rename_index(sql: &str, name: &str) -> Option<String> {
    let mut parser = Parser::new(sql)?;
    let _ = parser.accept("CREATE") && parser.accept("UNIQUE");
    if !parser.accept("INDEX") {
        return None;
    }
    let old = parser.peek()?;
    let (start, end) = (old.start, old.end);
    Some(format!("{}{}{}", &sql[..start], quote(name), &sql[end..]))
}

pub fn virtual_module(sql: &str) -> Option<&str> {
    let mut parser = Parser::new(sql)?;
    while !parser.accept("USING") {
        parser.next()?;
    }
    parser.next().map(|token| token.text)
}

pub fn terminated(sql: &str) -> String {
    let last_line = sql.rsplit('\n').next().unwrap_or_default();
    let separator = if last_line.contains("--") { "\n" } else { "" };
    format!("{sql}{separator};")
}

pub fn view_query(sql: &str) -> Option<&str> {
    let mut parser = Parser::new(sql)?;
    let mut depth = 0;
    loop {
        match parser.peek()?.text {
            "(" => depth += 1,
            ")" => depth -= 1,
            _ if depth == 0 && parser.accept("AS") => return Some(parser.rest()),
            _ => {}
        }
        parser.position += 1;
    }
}

#[derive(Clone, Copy, Debug)]
struct Token<'a> {
    text: &'a str,
    start: usize,
    end: usize,
}

struct Parser<'a> {
    sql: &'a str,
    tokens: Vec<Token<'a>>,
    position: usize,
}

impl<'a> Parser<'a> {
    fn new(sql: &'a str) -> Option<Self> {
        Some(Self {
            sql,
            tokens: tokens(sql)?,
            position: 0,
        })
    }

    fn peek(&self) -> Option<Token<'a>> {
        self.tokens.get(self.position).copied()
    }

    fn next(&mut self) -> Option<Token<'a>> {
        let token = self.peek()?;
        self.position += 1;
        Some(token)
    }

    fn is_at(&self, word: &str) -> bool {
        self.peek()
            .is_some_and(|token| token.text.eq_ignore_ascii_case(word))
    }

    fn is_followed_by(&self, word: &str) -> bool {
        let next = self.tokens.get(self.position + 1);
        next.is_some_and(|token| token.text.eq_ignore_ascii_case(word))
    }

    fn accept(&mut self, word: &str) -> bool {
        let is_at = self.is_at(word);
        self.position += usize::from(is_at);
        is_at
    }

    fn slice(&self, range: Range<usize>) -> &'a str {
        match self.tokens.get(range.clone()) {
            Some([first, .., last]) => &self.sql[first.start..last.end],
            Some([only]) => only.text,
            _ => "",
        }
    }

    fn rest(&self) -> &'a str {
        self.slice(self.position..self.tokens.len())
    }

    fn group(&mut self) -> Option<Range<usize>> {
        let start = self.position;
        let mut depth = 0;
        loop {
            match self.next()?.text {
                "(" => depth += 1,
                ")" => depth -= 1,
                _ => {}
            }
            if depth <= 0 {
                break;
            }
        }
        (self.tokens[start].text == "(").then_some(start + 1..self.position - 1)
    }

    fn list(&mut self) -> Option<Vec<Range<usize>>> {
        let group = self.group()?;
        let mut items = Vec::new();
        let mut start = group.start;
        let mut depth = 0;
        for index in group.clone() {
            match self.tokens[index].text {
                "(" => depth += 1,
                ")" => depth -= 1,
                "," if depth == 0 => {
                    items.push(start..index);
                    start = index + 1;
                }
                _ => {}
            }
        }
        items.push(start..group.end);
        Some(items)
    }

    fn name(&mut self) -> Option<String> {
        self.next().map(|token| unquote(token.text))
    }

    fn type_name(&mut self) -> Option<&'a str> {
        let start = self.position;
        while let Some(token) = self.peek() {
            let is_name = token.text.starts_with(is_word_start) || is_quoted(token.text);
            let starts_constraint = CONSTRAINT_WORDS.iter().any(|word| self.is_at(word));
            let is_generated = self.is_at("GENERATED") && self.is_followed_by("ALWAYS");
            if !is_name || starts_constraint || is_generated {
                break;
            }
            self.position += 1;
        }
        if self.position > start && self.is_at("(") {
            self.group()?;
        }
        Some(self.slice(start..self.position))
    }

    fn column(&mut self) -> Option<ColumnDefinition> {
        let name = self.name()?;
        let type_name = self.type_name()?.to_owned();
        let mut constraints = Vec::new();
        while !self.is_at(",") && !self.is_at(")") {
            constraints.extend(self.constraint(Some(&name))?);
        }
        Some(ColumnDefinition {
            name,
            type_name,
            constraints,
        })
    }

    fn constraint(&mut self, column: Option<&str>) -> Option<Option<Constraint>> {
        let mut name = None;
        while self.accept("CONSTRAINT") {
            name = Some(self.name()?);
        }
        if self.is_at(",") || self.is_at(")") {
            return Some(None);
        }
        let start = self.position;
        let own = || column.map(str::to_owned).into_iter().collect::<Vec<_>>();
        let word = self.next()?.text.to_ascii_uppercase();
        let kind = match word.as_str() {
            "PRIMARY" => {
                self.accept("KEY");
                ConstraintKind::PrimaryKey(self.key(column)?)
            }
            "UNIQUE" => ConstraintKind::Unique(self.key(column)?),
            "FOREIGN" => {
                self.accept("KEY");
                let columns = self.names()?;
                self.accept("REFERENCES");
                ConstraintKind::ForeignKey(self.references(columns)?)
            }
            "REFERENCES" => ConstraintKind::ForeignKey(self.references(own())?),
            "CHECK" => {
                self.group()?;
                self.on_conflict();
                ConstraintKind::Check
            }
            "NOT" => {
                self.accept("NULL").then_some(())?;
                self.on_conflict();
                ConstraintKind::NotNull
            }
            "NULL" => {
                self.on_conflict();
                ConstraintKind::Null
            }
            "COLLATE" => ConstraintKind::Collate(self.name()?),
            "DEFAULT" => {
                if self.is_at("(") {
                    self.group()?;
                } else {
                    let _ = self.accept("+") || self.accept("-");
                    self.next()?;
                }
                ConstraintKind::Default
            }
            "GENERATED" | "AS" => {
                if word == "GENERATED" {
                    (self.accept("ALWAYS") && self.accept("AS")).then_some(())?;
                }
                let group = self.group()?;
                let _ = self.accept("STORED") || self.accept("VIRTUAL");
                ConstraintKind::Generated {
                    expression: self.slice(group).to_owned(),
                }
            }
            _ => return None,
        };
        Some(Some(Constraint {
            name,
            kind,
            text: self.slice(start..self.position).to_owned(),
        }))
    }

    fn key(&mut self, column: Option<&str>) -> Option<KeyDefinition> {
        let mut key = KeyDefinition {
            columns: Vec::new(),
            autoincrement: false,
            is_plain: true,
        };
        if let Some(column) = column {
            key.columns.push(column.to_owned());
            if self.accept("ASC") || self.accept("DESC") {
                key.is_plain = false;
            }
        } else {
            for item in self.list()? {
                let tokens = &self.tokens[item];
                let (first, options) = tokens.split_first()?;
                key.columns.push(unquote(first.text));
                match options {
                    [] => {}
                    [only] if only.text.eq_ignore_ascii_case("AUTOINCREMENT") => {
                        key.autoincrement = true;
                    }
                    _ => key.is_plain = false,
                }
            }
        }
        if self.on_conflict() {
            key.is_plain = false;
        }
        key.autoincrement |= column.is_some() && self.accept("AUTOINCREMENT");
        Some(key)
    }

    fn on_conflict(&mut self) -> bool {
        let is_present = self.is_at("ON") && self.is_followed_by("CONFLICT");
        if is_present {
            self.position += 3;
        }
        is_present
    }

    fn names(&mut self) -> Option<Vec<String>> {
        let items = self.list()?;
        Some(
            items
                .into_iter()
                .filter_map(|item| self.tokens.get(item.start))
                .map(|token| unquote(token.text))
                .collect(),
        )
    }

    fn references(&mut self, columns: Vec<String>) -> Option<ForeignKeyDefinition> {
        let mut key = ForeignKeyDefinition {
            columns,
            table: self.name()?,
            referenced_columns: Vec::new(),
            on_update: "NO ACTION".to_owned(),
            on_delete: "NO ACTION".to_owned(),
            rest: String::new(),
        };
        if self.is_at("(") {
            key.referenced_columns = self.names()?;
        }
        loop {
            let start = self.position;
            if self.is_at("ON") && !self.is_followed_by("CONFLICT") {
                self.position += 1;
                let is_update = self.is_at("UPDATE");
                self.position += 1;
                let mut action = self.next()?.text.to_ascii_uppercase();
                if action == "SET" || action == "NO" {
                    action = format!("{action} {}", self.next()?.text.to_ascii_uppercase());
                }
                if is_update {
                    key.on_update = action;
                } else {
                    key.on_delete = action;
                }
                continue;
            }
            if self.accept("MATCH") {
                self.next()?;
            } else if self.is_at("DEFERRABLE")
                || self.is_at("NOT") && self.is_followed_by("DEFERRABLE")
            {
                self.accept("NOT");
                self.accept("DEFERRABLE");
                if self.accept("INITIALLY") {
                    self.next()?;
                }
            } else {
                return Some(key);
            }
            key.rest.push(' ');
            key.rest.push_str(self.slice(start..self.position));
        }
    }
}

fn tokens(sql: &str) -> Option<Vec<Token<'_>>> {
    let mut tokens = Vec::new();
    let mut start = 0;
    while let Some(first) = sql[start..].chars().next() {
        let rest = &sql[start..];
        let length = match first {
            _ if first.is_ascii_whitespace() => {
                start += 1;
                continue;
            }
            '-' if rest.starts_with("--") => {
                start += rest.find('\n').unwrap_or(rest.len());
                continue;
            }
            '/' if rest.starts_with("/*") => {
                start += rest[2..].find("*/").map_or(rest.len(), |end| end + 4);
                continue;
            }
            '\'' | '"' | '`' => quoted_length(rest, first)?,
            '[' => rest.find(']')? + 1,
            'x' | 'X' if rest[1..].starts_with('\'') => 1 + quoted_length(&rest[1..], '\'')?,
            _ if is_word_start(first) => rest
                .find(|c| !is_word_start(c) && !c.is_ascii_digit() && c != '$')
                .unwrap_or(rest.len()),
            '0'..='9' | '.' => number_length(rest),
            _ => first.len_utf8(),
        };
        tokens.push(Token {
            text: &rest[..length],
            start,
            end: start + length,
        });
        start += length;
    }
    Some(tokens)
}

fn is_word_start(character: char) -> bool {
    character.is_ascii_alphabetic() || character == '_' || !character.is_ascii()
}

fn is_quoted(text: &str) -> bool {
    text.starts_with(['\'', '"', '`', '['])
}

fn quoted_length(text: &str, quote: char) -> Option<usize> {
    let mut end = 1;
    loop {
        end += text[end..].find(quote)? + 1;
        if !text[end..].starts_with(quote) {
            return Some(end);
        }
        end += 1;
    }
}

fn number_length(text: &str) -> usize {
    let is_hex = text.starts_with("0x") || text.starts_with("0X");
    let mut previous = '0';
    text.find(|character: char| {
        let is_exponent_sign =
            !is_hex && matches!(previous, 'e' | 'E') && matches!(character, '+' | '-');
        previous = character;
        !(character.is_ascii_alphanumeric() || matches!(character, '.' | '_') || is_exponent_sign)
    })
    .unwrap_or(text.len())
}

fn unquote(text: &str) -> String {
    let Some(quote) = text.chars().next().filter(|_| is_quoted(text)) else {
        return text.to_owned();
    };
    let inside = &text[1..text.len() - 1];
    if quote == '[' {
        inside.to_owned()
    } else {
        inside.replace(&format!("{quote}{quote}"), &quote.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HARD: &str = r#"CREATE TABLE "đơn ""hàng"""(
  id INTEGER PRIMARY KEY ON CONFLICT REPLACE AUTOINCREMENT, -- the key, really
  [the name] varchar ( 20 , 3 ) CONSTRAINT nn NOT NULL ON CONFLICT FAIL DEFAULT 'a,)''b' COLLATE NOCASE,
  `untyped`,
  size decimal(10,2) DEFAULT -1.5e-3 CHECK (size > 0 /* ) */ AND "size" <> ')'),
  total GENERATED ALWAYS AS (size * (2 + 1)) STORED UNIQUE,
  half INT AS (size / 2),
  shop_id int REFERENCES "shop" ON DELETE SET NULL ON UPDATE SET DEFAULT NOT DEFERRABLE INITIALLY IMMEDIATE NULL,
  CONSTRAINT "a b" UNIQUE (size, half DESC) ON CONFLICT IGNORE
  CHECK (id <> 3),
  FOREIGN KEY (size, "half") REFERENCES other(a, [b]) MATCH FULL ON DELETE NO ACTION DEFERRABLE INITIALLY DEFERRED
) WITHOUT ROWID, STRICT"#;

    #[test]
    fn reads_a_hard_table() {
        let definition = Definition::parse(HARD).unwrap();
        let columns: Vec<_> = definition
            .columns
            .iter()
            .map(|column| (column.name.as_str(), column.type_name.as_str()))
            .collect();
        assert_eq!(
            columns,
            [
                ("id", "INTEGER"),
                ("the name", "varchar ( 20 , 3 )"),
                ("untyped", ""),
                ("size", "decimal(10,2)"),
                ("total", ""),
                ("half", "INT"),
                ("shop_id", "int"),
            ]
        );
        assert_eq!(definition.options, "WITHOUT ROWID, STRICT");
        let key = definition.primary_key().unwrap();
        assert!(key.autoincrement && !key.is_plain);
        assert_eq!(definition.columns[1].collation(), Some("NOCASE"));
        assert_eq!(
            definition.columns[4].generated_expression(),
            Some("size * (2 + 1)")
        );
        let named = definition.named_constraints("t");
        let names: Vec<_> = named.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "t_pkey",
                "t_size_check",
                "t_total_key",
                "t_shop_id_fkey",
                "a b",
                "t_check",
                "t_size_half_fkey",
            ]
        );
        let keys: Vec<_> = definition.foreign_keys().map(|(_, key)| key).collect();
        assert_eq!(keys[0].table, "shop");
        assert_eq!(keys[0].on_delete, "SET NULL");
        assert_eq!(keys[0].on_update, "SET DEFAULT");
        assert_eq!(keys[0].rest, " NOT DEFERRABLE INITIALLY IMMEDIATE");
        assert_eq!(keys[1].columns, ["size", "half"]);
        assert_eq!(keys[1].referenced_columns, ["a", "b"]);
        assert_eq!(keys[1].rest, " MATCH FULL DEFERRABLE INITIALLY DEFERRED");
    }

    #[test]
    fn writes_what_it_read() {
        let definition = Definition::parse(HARD).unwrap();

        let written = definition.create("t");

        assert_eq!(
            Definition::parse(written.trim_end_matches(';')),
            Some(definition)
        );
    }

    #[test]
    fn refuses_what_is_not_a_table() {
        assert_eq!(
            Definition::parse("CREATE VIRTUAL TABLE t USING fts5(a)"),
            None
        );
        assert_eq!(Definition::parse("CREATE TABLE t(a"), None);
        assert_eq!(Definition::parse(""), None);
    }

    #[test]
    fn accepts_only_type_names() {
        for (text, expected) in [
            ("", true),
            ("INTEGER", true),
            ("double precision", true),
            ("decimal(10, 2)", true),
            ("text NOT NULL", false),
            ("text, b int", false),
            ("text)", false),
            ("text;", false),
            ("text -- x", false),
            ("decimal(10", false),
        ] {
            assert_eq!(is_type_name(text), expected, "{text}");
        }
    }

    #[test]
    fn reads_indexes_and_views() {
        let sql = "CREATE UNIQUE INDEX [a b] ON t (lower(x, 1), \"y\" DESC) WHERE z";
        assert_eq!(
            rename_index(sql, "c").unwrap(),
            "CREATE UNIQUE INDEX \"c\" ON t (lower(x, 1), \"y\" DESC) WHERE z"
        );
        assert_eq!(index_columns(sql).unwrap(), ["lower(x, 1)", "\"y\" DESC"]);
        let sql = "CREATE VIEW v(\"as\") AS SELECT 1 AS x";
        assert_eq!(view_query(sql), Some("SELECT 1 AS x"));
    }
}
