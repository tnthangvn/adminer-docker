use std::collections::BTreeSet;

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Dependency {
    Extension {
        name: String,
        schema: String,
    },
    Collation {
        name: String,
        options: String,
    },
    Enum {
        name: String,
        labels: Vec<String>,
    },
    Domain {
        name: String,
        definition: String,
        checks: Vec<Check>,
    },
    Composite {
        name: String,
        attributes: Vec<String>,
    },
    Range {
        name: String,
        options: String,
    },
    Sequence {
        name: String,
        unlogged: bool,
        #[serde(rename = "type")]
        type_name: String,
        options: Sequence,
        owner: Option<String>,
    },
    Function {
        definition: String,
        language: String,
    },
    Server {
        definition: String,
    },
}

#[derive(Deserialize)]
pub struct Sequence {
    #[serde(rename = "seqstart")]
    pub start: i64,
    #[serde(rename = "seqincrement")]
    pub increment: i64,
    #[serde(rename = "seqmin")]
    pub min: i64,
    #[serde(rename = "seqmax")]
    pub max: i64,
    #[serde(rename = "seqcache")]
    pub cache: i64,
    #[serde(rename = "seqcycle")]
    pub cycle: bool,
}

#[derive(Deserialize)]
pub struct Relation {
    pub kind: String,
    pub identifier: String,
    pub unlogged: bool,
    pub populated: bool,
    pub options: Option<String>,
    pub foreign: Option<String>,
    pub partition_key: Option<String>,
    pub view_definition: Option<String>,
    pub comment: Option<String>,
    pub columns: Vec<Column>,
    pub constraints: Vec<Check>,
    pub indexes: Vec<Index>,
    pub foreign_keys: Vec<ForeignKey>,
    pub triggers: Vec<Trigger>,
    pub partitions: Vec<Partition>,
    pub parents: Vec<Parent>,
    #[serde(default)]
    pub inherits: Vec<String>,
}

#[derive(Deserialize)]
pub struct Column {
    pub identifier: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub options: Option<String>,
    pub collation: Option<String>,
    pub default: Option<String>,
    pub generated: String,
    pub identity: Option<IdentitySequence>,
    pub not_null: bool,
    pub comment: Option<String>,
}

#[derive(Deserialize)]
pub struct IdentitySequence {
    pub always: bool,
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub type_name: String,
    pub options: Sequence,
}

#[derive(Deserialize)]
pub struct Check {
    pub identifier: String,
    pub definition: String,
    pub valid: bool,
    pub comment: Option<String>,
}

#[derive(Deserialize)]
pub struct Index {
    pub identifier: String,
    pub definition: String,
    pub method: String,
    pub rest: Option<String>,
    pub constraint: bool,
    pub comment: Option<String>,
}

#[derive(Deserialize)]
pub struct ForeignKey {
    pub identifier: String,
    pub definition: String,
    pub inherited: bool,
    pub rest: Option<String>,
    pub comment: Option<String>,
}

#[derive(Deserialize)]
pub struct Trigger {
    pub identifier: String,
    pub definition: String,
    pub state: String,
    pub inherited: bool,
    pub comment: Option<String>,
}

#[derive(Deserialize)]
pub struct Partition {
    pub identifier: String,
    pub parent: String,
    pub bound: String,
    pub partition_key: Option<String>,
    pub foreign: Option<String>,
}

#[derive(Deserialize)]
pub struct Parent {
    pub identifier: String,
    pub bound: Option<String>,
}

pub fn script(
    relation: &Relation,
    schemas: &BTreeSet<String>,
    dependencies: &[Dependency],
) -> String {
    let mut statements: Vec<_> = schemas.iter().map(|name| create_schema(name)).collect();
    if dependencies.iter().any(Dependency::is_sql_function) {
        statements.push("SET check_function_bodies = false;".to_owned());
    }
    statements.extend(dependencies.iter().flat_map(Dependency::create));
    statements.extend(create_relation(relation));
    statements.extend(dependencies.iter().filter_map(Dependency::own));
    statements.extend(relation.partitions.iter().map(create_partition));
    statements.extend(unchecked_constraints(relation));
    statements.extend(create_indexes(relation));
    statements.extend(create_triggers(relation));
    statements.extend(comments(relation));
    statements.extend(attach_to_parents(relation));
    statements.extend(add_foreign_keys(relation));
    statements.join("\n\n")
}

pub fn create_schema(schema: &str) -> String {
    format!("CREATE SCHEMA IF NOT EXISTS {schema};")
}

impl Dependency {
    pub fn is_repeatable(&self) -> bool {
        matches!(
            self,
            Self::Extension { .. } | Self::Sequence { .. } | Self::Function { .. }
        )
    }

    fn is_sql_function(&self) -> bool {
        matches!(self, Self::Function { language, .. } if language == "sql")
    }

    pub fn create(&self) -> Vec<String> {
        match self {
            Self::Extension { name, schema } => vec![format!(
                "CREATE EXTENSION IF NOT EXISTS {name} WITH SCHEMA {schema};"
            )],
            Self::Collation { name, options } => {
                vec![format!("CREATE COLLATION {name} ({options});")]
            }
            Self::Enum { name, labels } => vec![format!(
                "CREATE TYPE {name} AS ENUM {};",
                block(labels.iter().cloned())
            )],
            Self::Domain {
                name,
                definition,
                checks,
            } => {
                let mut domain = format!("CREATE DOMAIN {name} AS {definition}");
                for check in checks.iter().filter(|check| check.valid) {
                    domain.push_str(&format!("\n    {}", check.clause()));
                }
                let mut statements = vec![format!("{domain};")];
                statements.extend(
                    checks
                        .iter()
                        .filter(|check| !check.valid)
                        .map(|check| format!("ALTER DOMAIN {name} ADD {};", check.clause())),
                );
                statements
            }
            Self::Composite { name, attributes } => vec![format!(
                "CREATE TYPE {name} AS {};",
                block(attributes.iter().cloned())
            )],
            Self::Range { name, options } => {
                vec![format!("CREATE TYPE {name} AS RANGE ({options});")]
            }
            Self::Sequence {
                name,
                unlogged,
                type_name,
                options,
                ..
            } => {
                let unlogged = if *unlogged { "UNLOGGED " } else { "" };
                let mut sequence = format!("CREATE {unlogged}SEQUENCE IF NOT EXISTS {name}");
                if type_name != "bigint" {
                    sequence.push_str(&format!(" AS {type_name}"));
                }
                for option in options.changed(type_name) {
                    sequence.push_str(&format!(" {option}"));
                }
                vec![format!("{sequence};")]
            }
            Self::Function { definition, .. } => vec![format!("{};", definition.trim_end())],
            Self::Server { definition } => vec![format!("{definition};")],
        }
    }

    pub fn own(&self) -> Option<String> {
        match self {
            Self::Sequence {
                name,
                owner: Some(owner),
                ..
            } => Some(format!("ALTER SEQUENCE {name} OWNED BY {owner};")),
            _ => None,
        }
    }
}

impl Sequence {
    fn changed(&self, type_name: &str) -> Vec<String> {
        let (type_min, type_max) = match type_name {
            "smallint" => (i16::MIN.into(), i16::MAX.into()),
            "integer" => (i32::MIN.into(), i32::MAX.into()),
            _ => (i64::MIN, i64::MAX),
        };
        let (min, max, start) = if self.increment > 0 {
            (1, type_max, self.min)
        } else {
            (type_min, -1, self.max)
        };
        [
            (self.increment != 1).then(|| format!("INCREMENT BY {}", self.increment)),
            (self.min != min).then(|| format!("MINVALUE {}", self.min)),
            (self.max != max).then(|| format!("MAXVALUE {}", self.max)),
            (self.start != start).then(|| format!("START WITH {}", self.start)),
            (self.cache != 1).then(|| format!("CACHE {}", self.cache)),
            self.cycle.then(|| "CYCLE".to_owned()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

impl Relation {
    pub fn needs_other_tables(&self) -> bool {
        self.view_definition.is_some() || !self.parents.is_empty()
    }

    pub fn object_kind(&self) -> &'static str {
        match self.kind.as_str() {
            "v" => "VIEW",
            "m" => "MATERIALIZED VIEW",
            "f" => "FOREIGN TABLE",
            _ => "TABLE",
        }
    }
}

impl Check {
    fn clause(&self) -> String {
        format!("CONSTRAINT {} {}", self.identifier, self.definition)
    }
}

impl Column {
    pub fn definition(&self) -> String {
        let mut definition = format!("{} {}", self.identifier, self.type_name);
        if let Some(options) = &self.options {
            definition.push_str(&format!(" OPTIONS ({options})"));
        }
        if let Some(collation) = &self.collation {
            definition.push_str(&format!(" COLLATE {collation}"));
        }
        if let Some(identity) = &self.identity {
            definition.push_str(&format!(" {}", identity.definition()));
        } else if let Some(default) = &self.default {
            definition.push_str(&match self.generated.as_str() {
                "s" => format!(" GENERATED ALWAYS AS ({default}) STORED"),
                "v" => format!(" GENERATED ALWAYS AS ({default}) VIRTUAL"),
                _ => format!(" DEFAULT {default}"),
            });
        }
        if self.not_null {
            definition.push_str(" NOT NULL");
        }
        definition
    }
}

impl IdentitySequence {
    fn definition(&self) -> String {
        let mode = if self.always { "ALWAYS" } else { "BY DEFAULT" };
        let mut options = self.options.changed(&self.type_name);
        if let Some(name) = &self.name {
            options.insert(0, format!("SEQUENCE NAME {name}"));
        }
        if options.is_empty() {
            format!("GENERATED {mode} AS IDENTITY")
        } else {
            format!("GENERATED {mode} AS IDENTITY ({})", options.join(" "))
        }
    }
}

pub fn create_relation(relation: &Relation) -> Vec<String> {
    let name = &relation.identifier;
    let kind = relation.object_kind();
    let options = relation
        .options
        .as_ref()
        .map(|options| format!(" WITH ({options})"))
        .unwrap_or_default();
    if let Some(definition) = &relation.view_definition {
        let query = definition.trim_end().trim_end_matches(';');
        let data = if relation.populated {
            ""
        } else {
            "\nWITH NO DATA"
        };
        let mut statements = vec![format!("CREATE {kind} {name}{options} AS\n{query}{data};")];
        statements.extend(relation.columns.iter().filter_map(|column| {
            let default = column.default.as_ref()?;
            Some(format!(
                "ALTER VIEW {name} ALTER COLUMN {} SET DEFAULT {default};",
                column.identifier
            ))
        }));
        return statements;
    }

    let unlogged = if relation.unlogged { "UNLOGGED " } else { "" };
    let columns = relation.columns.iter().map(Column::definition);
    let constraints = relation.constraints.iter().filter(|part| part.valid);
    let mut table = format!(
        "CREATE {unlogged}{kind} {name} {}",
        block(columns.chain(constraints.map(Check::clause)))
    );
    if !relation.inherits.is_empty() {
        table.push_str(&format!("\nINHERITS ({})", relation.inherits.join(", ")));
    }
    if let Some(key) = &relation.partition_key {
        table.push_str(&format!("\nPARTITION BY {key}"));
    }
    if let Some(foreign) = &relation.foreign {
        table.push_str(&format!("\n{foreign}"));
    }
    if !options.is_empty() {
        table.push_str(&format!("\n{}", options.trim_start()));
    }
    vec![format!("{table};")]
}

pub fn create_partition(partition: &Partition) -> String {
    let kind = if partition.foreign.is_some() {
        "FOREIGN TABLE"
    } else {
        "TABLE"
    };
    let mut statement = format!(
        "CREATE {kind} {} PARTITION OF {} {}",
        partition.identifier, partition.parent, partition.bound
    );
    if let Some(key) = &partition.partition_key {
        statement.push_str(&format!(" PARTITION BY {key}"));
    }
    if let Some(foreign) = &partition.foreign {
        statement.push_str(&format!(" {foreign}"));
    }
    format!("{statement};")
}

pub fn unchecked_constraints(relation: &Relation) -> Vec<String> {
    let unchecked = relation.constraints.iter().filter(|part| !part.valid);
    unchecked
        .map(|check| add_constraint(relation, &check.clause()))
        .collect()
}

pub fn create_indexes(relation: &Relation) -> Vec<String> {
    let indexes = relation.indexes.iter().filter(|index| !index.constraint);
    indexes
        .map(|index| format!("{};", index.definition))
        .collect()
}

pub fn create_triggers(relation: &Relation) -> Vec<String> {
    let mut statements = Vec::new();
    for trigger in relation.triggers.iter().filter(|part| !part.inherited) {
        statements.push(format!("{};", trigger.definition));
        let state = match trigger.state.as_str() {
            "D" => "DISABLE",
            "R" => "ENABLE REPLICA",
            "A" => "ENABLE ALWAYS",
            _ => continue,
        };
        statements.push(format!(
            "ALTER TABLE {} {state} TRIGGER {};",
            relation.identifier, trigger.identifier
        ));
    }
    statements
}

pub fn comments(relation: &Relation) -> Vec<String> {
    let table = &relation.identifier;
    let own = relation
        .comment
        .iter()
        .map(|text| comment_on(relation.object_kind(), table, text));
    let columns = relation.columns.iter().filter_map(|column| {
        let target = format!("{table}.{}", column.identifier);
        Some(comment_on("COLUMN", &target, column.comment.as_ref()?))
    });
    let constraints = relation.constraints.iter().filter_map(|constraint| {
        let target = format!("{} ON {table}", constraint.identifier);
        Some(comment_on(
            "CONSTRAINT",
            &target,
            constraint.comment.as_ref()?,
        ))
    });
    let indexes = relation.indexes.iter().filter_map(|index| {
        Some(comment_on(
            "INDEX",
            &index.identifier,
            index.comment.as_ref()?,
        ))
    });
    let triggers = relation.triggers.iter().filter_map(|trigger| {
        let target = format!("{} ON {table}", trigger.identifier);
        let text = trigger.comment.as_ref().filter(|_| !trigger.inherited)?;
        Some(comment_on("TRIGGER", &target, text))
    });
    own.chain(columns)
        .chain(constraints)
        .chain(indexes)
        .chain(triggers)
        .collect()
}

pub fn attach_to_parents(relation: &Relation) -> Vec<String> {
    let table = &relation.identifier;
    let parents = relation.parents.iter();
    parents
        .map(|parent| match &parent.bound {
            Some(bound) => format!(
                "ALTER TABLE {} ATTACH PARTITION {table} {bound};",
                parent.identifier
            ),
            None => format!("ALTER TABLE {table} INHERIT {};", parent.identifier),
        })
        .collect()
}

pub fn add_foreign_keys(relation: &Relation) -> Vec<String> {
    let mut statements = Vec::new();
    for key in relation.foreign_keys.iter().filter(|key| !key.inherited) {
        let clause = format!("CONSTRAINT {} {}", key.identifier, key.definition);
        statements.push(add_constraint(relation, &clause));
        if let Some(comment) = &key.comment {
            let target = format!("{} ON {}", key.identifier, relation.identifier);
            statements.push(comment_on("CONSTRAINT", &target, comment));
        }
    }
    statements
}

pub fn add_constraint(relation: &Relation, clause: &str) -> String {
    let kind = relation.object_kind();
    format!("ALTER {kind} {} ADD {clause};", relation.identifier)
}

pub fn comment_on(kind: &str, target: &str, text: &str) -> String {
    format!("COMMENT ON {kind} {target} IS {text};")
}

fn block(lines: impl Iterator<Item = String>) -> String {
    let lines: Vec<_> = lines.map(|line| format!("\n    {line}")).collect();
    format!("({}\n)", lines.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sequence(increment: i64, min: i64, max: i64, start: i64) -> Sequence {
        Sequence {
            start,
            increment,
            min,
            max,
            cache: 1,
            cycle: false,
        }
    }

    #[test]
    fn writes_only_the_sequence_options_that_differ() {
        let cases = [
            ("bigint", sequence(1, 1, i64::MAX, 1), ""),
            ("integer", sequence(1, 1, i32::MAX.into(), 1), ""),
            (
                "smallint",
                sequence(-1, i16::MIN.into(), -1, -1),
                "INCREMENT BY -1",
            ),
            (
                "integer",
                sequence(5, 10, 100, 20),
                "INCREMENT BY 5 MINVALUE 10 MAXVALUE 100 START WITH 20",
            ),
            (
                "bigint",
                sequence(1, 1, i32::MAX.into(), 1),
                "MAXVALUE 2147483647",
            ),
        ];

        for (type_name, options, expected) in cases {
            assert_eq!(options.changed(type_name).join(" "), expected);
        }
    }

    #[test]
    fn writes_column_definitions() {
        let column = |default: Option<&str>, generated: &str, not_null| Column {
            identifier: "\"Tên\"".to_owned(),
            type_name: "text".to_owned(),
            options: None,
            collation: Some("pg_catalog.\"C\"".to_owned()),
            default: default.map(str::to_owned),
            generated: generated.to_owned(),
            identity: None,
            not_null,
            comment: None,
        };
        let cases = [
            (column(None, "", false), ""),
            (
                column(Some("'x'::text"), "", true),
                " DEFAULT 'x'::text NOT NULL",
            ),
            (
                column(Some("a || b"), "s", false),
                " GENERATED ALWAYS AS (a || b) STORED",
            ),
            (
                column(Some("a || b"), "v", false),
                " GENERATED ALWAYS AS (a || b) VIRTUAL",
            ),
        ];

        for (column, expected) in cases {
            let prefix = "\"Tên\" text COLLATE pg_catalog.\"C\"";
            assert_eq!(column.definition(), format!("{prefix}{expected}"));
        }
    }
}
