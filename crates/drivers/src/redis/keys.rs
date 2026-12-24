use std::{
    collections::{BTreeMap, HashSet},
    time::{Duration, Instant},
};

use ig_core::{
    AppError, ErrorCode, KeyPage, KeySearch, RedisDatabase, RedisKey, RedisKeyType, RedisOverview,
};
use redis::{Value, cmd, pipe};

use super::{link::Live, text};

pub const MAX_LIMIT: u32 = 1000;
pub const TIME_BUDGET: Duration = Duration::from_millis(800);
const DEFAULT_DATABASES: u32 = 16;

pub async fn overview(live: &Live) -> Result<RedisOverview, AppError> {
    let replies: Vec<Value> = live
        .ask_all(
            pipe()
                .cmd("INFO")
                .cmd("CONFIG")
                .arg("GET")
                .arg("databases")
                .ignore_errors(),
        )
        .await?;
    let info = replies.first().and_then(string);
    let configured = match replies.get(1) {
        Some(Value::Array(pair)) => pair.get(1).and_then(string),
        _ => None,
    };
    let field = |name: &str| {
        info.as_deref()?
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
            .map(str::to_owned)
    };
    let used = info.as_deref().map(keys_per_database);
    let highest = used
        .as_ref()
        .and_then(|used| used.last_key_value())
        .map_or(0, |(index, _)| index + 1);
    let count = configured
        .and_then(|count| count.parse().ok())
        .unwrap_or(DEFAULT_DATABASES);
    Ok(RedisOverview {
        databases: (0..count.max(highest))
            .map(|index| RedisDatabase {
                index,
                keys: used
                    .as_ref()
                    .map(|used| used.get(&index).copied().unwrap_or(0)),
            })
            .collect(),
        version: field("valkey_version").or_else(|| field("redis_version")),
        used_memory_bytes: field("used_memory").and_then(|bytes| bytes.parse().ok()),
    })
}

pub async fn search(live: &Live, search: &KeySearch) -> Result<KeyPage, AppError> {
    let started = Instant::now();
    let limit = search.limit.clamp(1, MAX_LIMIT);
    let mut cursor = parse_cursor(search.cursor.as_deref())?;
    let mut count = limit;
    let mut seen = HashSet::new();
    let mut keys = Vec::new();
    loop {
        let mut scan = cmd("SCAN");
        scan.arg(cursor).arg("COUNT").arg(count);
        if !search.pattern.is_empty() {
            scan.arg("MATCH").arg(&search.pattern);
        }
        if let Some(name) = search.kind.and_then(type_name) {
            scan.arg("TYPE").arg(name);
        }
        let (next, mut batch): (u64, Vec<Vec<u8>>) = live.ask(&scan).await?;
        batch.retain(|key| seen.insert(key.clone()));
        let mut found = describe(live, &batch).await?;
        found.retain(|key| search.kind.is_none_or(|kind| key.kind == kind));
        if found.len() < count as usize / 4 {
            count = (count * 2).min(MAX_LIMIT);
        }
        keys.extend(found);
        cursor = next;
        if cursor == 0 || keys.len() >= limit as usize || started.elapsed() >= TIME_BUDGET {
            break;
        }
    }
    Ok(KeyPage {
        keys,
        cursor: next_cursor(cursor),
    })
}

pub async fn describe(live: &Live, keys: &[Vec<u8>]) -> Result<Vec<RedisKey>, AppError> {
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let mut questions = pipe();
    for key in keys {
        questions.cmd("TYPE").arg(key);
        questions.cmd("PTTL").arg(key);
        questions.cmd("MEMORY").arg("USAGE").arg(key);
    }
    let replies: Vec<Value> = live.ask_all(questions.ignore_errors()).await?;
    Ok(keys
        .iter()
        .zip(replies.chunks(3))
        .filter_map(|(key, replies)| {
            let kind = match &replies[0] {
                Value::SimpleString(name) if name == "none" => return None,
                Value::SimpleString(name) => key_type(name),
                _ => RedisKeyType::Other,
            };
            Some(RedisKey {
                key: text::encode(key),
                kind,
                ttl_ms: number(&replies[1]),
                bytes: number(&replies[2]),
            })
        })
        .collect())
}

pub fn parse_cursor(cursor: Option<&str>) -> Result<u64, AppError> {
    cursor
        .map_or(Ok(0), str::parse)
        .map_err(|_| ErrorCode::RequestInvalid.into())
}

pub fn next_cursor(cursor: u64) -> Option<String> {
    (cursor != 0).then(|| cursor.to_string())
}

pub fn key_type(name: &str) -> RedisKeyType {
    match name {
        "string" => RedisKeyType::String,
        "hash" => RedisKeyType::Hash,
        "list" => RedisKeyType::List,
        "set" => RedisKeyType::Set,
        "zset" => RedisKeyType::Zset,
        "stream" => RedisKeyType::Stream,
        _ => RedisKeyType::Other,
    }
}

fn type_name(kind: RedisKeyType) -> Option<&'static str> {
    Some(match kind {
        RedisKeyType::String => "string",
        RedisKeyType::Hash => "hash",
        RedisKeyType::List => "list",
        RedisKeyType::Set => "set",
        RedisKeyType::Zset => "zset",
        RedisKeyType::Stream => "stream",
        RedisKeyType::Other => return None,
    })
}

fn number(reply: &Value) -> Option<u64> {
    match reply {
        Value::Int(number) => u64::try_from(*number).ok(),
        _ => None,
    }
}

fn string(reply: &Value) -> Option<String> {
    match reply {
        Value::BulkString(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        _ => None,
    }
}

fn keys_per_database(info: &str) -> BTreeMap<u32, u64> {
    info.lines()
        .filter_map(|line| {
            let (index, stats) = line.strip_prefix("db")?.split_once(":keys=")?;
            let keys = stats.split(',').next()?;
            Some((index.parse().ok()?, keys.parse().ok()?))
        })
        .collect()
}
