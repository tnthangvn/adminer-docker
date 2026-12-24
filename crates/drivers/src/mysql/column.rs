use ig_core::{AppError, Column, ColumnKind, TableKind, TablePath};
use mysql_async::Value;

use super::{
    condition::Values,
    create::{list, tokens},
    errors::refused,
    pool::{Connection, Fields},
    value::{quote, unquote, written},
};

const COLUMNS: &str = "\
SELECT t.TABLE_TYPE, t.CREATE_OPTIONS, t.TABLE_COMMENT, c.COLUMN_NAME, c.COLUMN_TYPE, c.DATA_TYPE,
    c.IS_NULLABLE, c.COLUMN_DEFAULT, c.EXTRA, c.COLUMN_COMMENT, c.CHARACTER_SET_NAME,
    c.COLLATION_NAME, c.GENERATION_EXPRESSION
FROM information_schema.TABLES t
LEFT JOIN information_schema.COLUMNS c
    ON c.TABLE_SCHEMA = t.TABLE_SCHEMA AND c.TABLE_NAME = t.TABLE_NAME
WHERE t.TABLE_SCHEMA = ? AND t.TABLE_NAME = ? AND t.TABLE_TYPE <> 'SEQUENCE'
ORDER BY c.ORDINAL_POSITION";

const JSON_COLUMNS: &str = "\
SELECT CONSTRAINT_NAME
FROM information_schema.CHECK_CONSTRAINTS
WHERE CONSTRAINT_SCHEMA = ? AND TABLE_NAME = ? AND LEVEL = 'Column'
    AND CHECK_CLAUSE LIKE 'json_valid(%'";

const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Boolean,
    Signed,
    Unsigned,
    Decimal,
    Float,
    Double,
    Bit(usize),
    Binary,
    Geometry,
    Json,
    Characters,
    Other,
}

pub struct TableColumn {
    pub column: Column,
    pub identifier: String,
    pub collation: Option<String>,
    pub is_auto_increment: bool,
    charset: Option<String>,
    class: Class,
}

pub struct Head {
    pub kind: TableKind,
    pub comment: Option<String>,
}

impl TableColumn {
    pub fn text(&self) -> String {
        let name = &self.identifier;
        match self.class {
            Class::Characters | Class::Float | Class::Double => name.clone(),
            Class::Boolean => format!(
                "CASE {name} WHEN 0 THEN 'false' WHEN 1 THEN 'true' ELSE CAST({name} AS CHAR) END"
            ),
            Class::Bit(length) => format!("LPAD(BIN({name} + 0), {length}, '0')"),
            Class::Binary => format!("CONCAT('0x', HEX({name}))"),
            Class::Geometry => format!(
                "CONCAT(IF(ST_SRID({name}) = 0, '', CONCAT('SRID=', ST_SRID({name}), ';')), \
                ST_AsText({name}))"
            ),
            Class::Signed | Class::Unsigned | Class::Decimal | Class::Json | Class::Other => {
                format!("CAST({name} AS CHAR)")
            }
        }
    }

    pub fn exported_text(&self) -> String {
        match self.class {
            Class::Boolean => format!("CAST({} AS CHAR)", self.identifier),
            _ => self.text(),
        }
    }

    pub fn dumped(&self) -> String {
        let name = &self.identifier;
        match self.class {
            Class::Bit(_) => format!("{name} + 0"),
            Class::Decimal | Class::Json | Class::Other => format!("CAST({name} AS CHAR)"),
            _ => name.clone(),
        }
    }

    pub fn lost_text(&self) -> Option<String> {
        let name = &self.identifier;
        (self.class == Class::Characters && !self.has_unicode()).then(|| {
            format!(
                "IF(CHAR_LENGTH(REPLACE(CONVERT({name} USING utf8mb4), '?', '')) \
                < CHAR_LENGTH(REPLACE({name}, '?', '')), HEX({name}), NULL)"
            )
        })
    }

    pub fn write_dumped(&self, value: Value, output: &mut Vec<u8>) {
        match (self.class, value) {
            (_, Value::NULL) => output.extend_from_slice(b"NULL"),
            (Class::Binary | Class::Geometry, Value::Bytes(bytes)) if bytes.is_empty() => {
                output.extend_from_slice(b"''");
            }
            (Class::Binary | Class::Geometry, Value::Bytes(bytes)) => {
                output.extend_from_slice(b"0x");
                for byte in bytes {
                    output.extend([byte >> 4, byte & 15].map(|digit| HEX_DIGITS[digit as usize]));
                }
            }
            (Class::Decimal, Value::Bytes(digits)) => output.extend_from_slice(&digits),
            (_, value) => output.extend_from_slice(written(&value).as_bytes()),
        }
    }

    pub fn text_start(&self, length: u32) -> String {
        match self.class {
            Class::Float | Class::Double => self.identifier.clone(),
            Class::Binary => format!(
                "LEFT(CONCAT('0x', HEX(LEFT({}, {length}))), {length})",
                self.identifier
            ),
            _ => format!("LEFT({}, {length})", self.text()),
        }
    }

    pub fn folded_text(&self) -> String {
        folded(&self.text())
    }

    pub fn operand(&self) -> String {
        match self.class {
            Class::Json => format!("CAST({} AS CHAR) COLLATE utf8mb4_bin", self.identifier),
            _ => self.identifier.clone(),
        }
    }

    pub fn regex_operand(&self, regex: &str) -> String {
        if self.class == Class::Characters && !self.has_unicode() && !regex.is_ascii() {
            format!("CONVERT({} USING utf8mb4)", self.identifier)
        } else {
            self.text()
        }
    }

    pub fn is_characters(&self) -> bool {
        self.class == Class::Characters
    }

    fn has_unicode(&self) -> bool {
        let charset = self.charset.as_deref();
        charset.is_none_or(|charset| charset.starts_with("utf8"))
    }

    pub fn may_lack(&self, text: &str) -> bool {
        let charset = self.charset.as_deref();
        self.class == Class::Characters
            && !text.is_ascii()
            && charset.is_some_and(|charset| charset != "utf8mb4")
    }

    pub fn bind_compared(&self, text: &str, values: &mut Values<'_>) -> Result<String, AppError> {
        let (true, Some(charset), Some(collation)) =
            (self.may_lack(text), &self.charset, &self.collation)
        else {
            return self.bind(text, values);
        };
        let [first, second, third] =
            [(); 3].map(|()| format!("CONVERT({} USING utf8mb4)", values.add(Value::from(text))));
        Ok(format!(
            "IF(CONVERT(CONVERT({first} USING {charset}) USING utf8mb4) = {second} \
            COLLATE utf8mb4_bin, CONVERT({third} USING {charset}), NULL) COLLATE {collation}"
        ))
    }

    pub fn is_text(&self) -> bool {
        self.class == Class::Characters && self.column.kind == ColumnKind::Text
    }

    pub fn bind(&self, text: &str, values: &mut Values<'_>) -> Result<String, AppError> {
        let trimmed = text.trim();
        let value = match self.class {
            Class::Boolean => match trimmed {
                "true" => Some(Value::Int(1)),
                "false" => Some(Value::Int(0)),
                number => number.parse().ok().map(Value::Int),
            },
            Class::Signed => trimmed.parse().ok().map(Value::Int),
            Class::Unsigned => trimmed.parse().ok().map(Value::UInt),
            Class::Float => number(trimmed).map(|number| Value::Float(number as f32)),
            Class::Double => number(trimmed).map(Value::Double),
            Class::Bit(length) => (trimmed.len() <= length)
                .then(|| u64::from_str_radix(trimmed, 2).ok())
                .flatten()
                .map(Value::UInt),
            Class::Decimal => {
                let value = number(trimmed);
                if value.is_none() || trimmed.contains(['e', 'E']) {
                    value.map(Value::Double)
                } else {
                    let fraction = trimmed
                        .split_once('.')
                        .map_or(0, |(_, digits)| digits.len());
                    let value = values.add(Value::from(trimmed));
                    return Ok(format!(
                        "CAST({value} AS DECIMAL(65, {}))",
                        fraction.min(30)
                    ));
                }
            }
            Class::Binary => {
                let digits = text.strip_prefix("0x").filter(|digits| {
                    digits.len() % 2 == 0 && digits.bytes().all(|c| c.is_ascii_hexdigit())
                });
                let digits = digits.map_or_else(|| hex(text.as_bytes()), str::to_owned);
                return Ok(format!("UNHEX({})", values.add(Value::from(digits))));
            }
            Class::Geometry => {
                let parts = text.strip_prefix("SRID=").and_then(|t| t.split_once(';'));
                let (srid, shape) = match parts {
                    Some((srid, shape)) => (srid.parse::<u32>().ok(), shape),
                    None => (Some(0), text),
                };
                if let Some(srid) = srid {
                    let shape = values.add(Value::from(shape));
                    return Ok(format!("ST_GeomFromText({shape}, {srid})"));
                }
                None
            }
            Class::Json | Class::Characters | Class::Other => Some(Value::from(text)),
        };
        let value = value.ok_or_else(|| {
            let name = &self.column.name;
            refused(format!("Invalid value for column '{name}': '{text}'"))
        })?;
        Ok(values.add(value))
    }
}

pub fn folded(text: &str) -> String {
    format!("LOWER(CONVERT({text} USING utf8mb4)) COLLATE utf8mb4_bin")
}

fn number(text: &str) -> Option<f64> {
    text.parse().ok().filter(|number: &f64| number.is_finite())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

pub async fn columns(
    client: &mut Connection,
    table: TablePath<'_>,
) -> Result<Option<(Head, Vec<TableColumn>)>, AppError> {
    let path = || vec![Value::from(table.database), Value::from(table.table)];
    let rows = client.query::<13>(COLUMNS, path()).await?;
    let json_columns = if client.is_mariadb {
        client.query::<1>(JSON_COLUMNS, path()).await?
    } else {
        Vec::new()
    };
    let head = rows.first().map(|[kind, options, comment, ..]| {
        let kind = table_kind(kind.as_deref(), options.as_deref());
        Head {
            kind,
            comment: table_comment(kind, comment.clone()),
        }
    });
    let columns = rows
        .into_iter()
        .filter_map(|row| read(row, &json_columns))
        .collect();
    Ok(head.map(|head| (head, columns)))
}

fn read(row: Fields<13>, json_columns: &[Fields<1>]) -> Option<TableColumn> {
    let [
        _,
        _,
        _,
        name,
        type_name,
        data_type,
        nullable,
        default,
        extra,
        comment,
        charset,
        collation,
        generation,
    ] = row;
    let name = name?;
    let type_name = type_name.unwrap_or_default();
    let data_type = data_type.unwrap_or_default().to_ascii_lowercase();
    let extra = extra.unwrap_or_default().to_ascii_lowercase();
    let is_json = json_columns
        .iter()
        .any(|[json]| json.as_ref() == Some(&name));
    let kind = if is_json {
        ColumnKind::Json
    } else {
        column_kind(&data_type, &type_name)
    };
    let is_auto_increment = extra.contains("auto_increment");
    Some(TableColumn {
        identifier: quote(&name),
        class: class(kind, &data_type, &type_name),
        charset,
        collation,
        is_auto_increment,
        column: Column {
            kind,
            nullable: nullable.as_deref() == Some("YES"),
            primary_key: false,
            has_default: is_auto_increment || default.is_some_and(|default| default != "NULL"),
            generated: generation.is_some_and(|expression| !expression.is_empty()),
            comment: comment.filter(|comment| !comment.is_empty()),
            enum_values: (kind == ColumnKind::Enum).then(|| enum_values(&type_name)),
            references: None,
            type_name,
            name,
        },
    })
}

fn enum_values(type_name: &str) -> Vec<String> {
    let words = tokens(type_name);
    let group = words.get(1).copied().unwrap_or_default();
    list(group).into_iter().map(unquote).collect()
}

fn class(kind: ColumnKind, data_type: &str, type_name: &str) -> Class {
    match (kind, data_type) {
        (ColumnKind::Boolean, _) => Class::Boolean,
        (ColumnKind::Json, _) => Class::Json,
        (ColumnKind::Binary, _) => Class::Binary,
        (ColumnKind::Text | ColumnKind::Enum, _) | (_, "set") => Class::Characters,
        (_, "decimal") => Class::Decimal,
        (_, "float") => Class::Float,
        (_, "double") => Class::Double,
        (ColumnKind::Number, _) if type_name.contains("unsigned") => Class::Unsigned,
        (ColumnKind::Number, _) => Class::Signed,
        (_, "bit") => {
            let length = tokens(type_name)
                .get(1)
                .and_then(|group| group.trim_matches(['(', ')']).parse().ok());
            Class::Bit(length.unwrap_or(1))
        }
        (
            _,
            "geometry" | "point" | "linestring" | "polygon" | "multipoint" | "multilinestring"
            | "multipolygon" | "geomcollection" | "geometrycollection",
        ) => Class::Geometry,
        _ => Class::Other,
    }
}

pub fn column_kind(data_type: &str, type_name: &str) -> ColumnKind {
    match data_type {
        "tinyint" if type_name == "tinyint(1)" => ColumnKind::Boolean,
        "tinyint" | "smallint" | "mediumint" | "int" | "bigint" | "decimal" | "float"
        | "double" | "year" => ColumnKind::Number,
        "char" | "varchar" | "tinytext" | "text" | "mediumtext" | "longtext" => ColumnKind::Text,
        "date" => ColumnKind::Date,
        "time" => ColumnKind::Time,
        "datetime" | "timestamp" => ColumnKind::Timestamp,
        "json" => ColumnKind::Json,
        "binary" | "varbinary" | "tinyblob" | "blob" | "mediumblob" | "longblob" | "vector" => {
            ColumnKind::Binary
        }
        "enum" => ColumnKind::Enum,
        "uuid" => ColumnKind::Uuid,
        _ => ColumnKind::Other,
    }
}

pub fn table_kind(table_type: Option<&str>, options: Option<&str>) -> TableKind {
    match table_type {
        Some("VIEW" | "SYSTEM VIEW") => TableKind::View,
        _ if options.is_some_and(|options| options.contains("partitioned")) => {
            TableKind::PartitionedTable
        }
        _ => TableKind::Table,
    }
}

pub fn table_comment(kind: TableKind, comment: Option<String>) -> Option<String> {
    comment.filter(|comment| kind != TableKind::View && !comment.is_empty())
}
