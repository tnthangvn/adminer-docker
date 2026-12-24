use ig_core::{
    Affected, ErrorCode, KeyError, KeyExpiry, KeyRename, KeyWrite, KeyWriteMode, RedisEntry,
    RedisKeyType, RedisText,
};
use redis::{Cmd, cmd, pipe};

use super::{link::Live, text};

const ENTRIES_PER_COMMAND: usize = 1000;
const DRAFT_TTL_MS: u64 = 60_000;
const MAX_TTL_MS: u64 = 1 << 53;

pub async fn set(live: &Live, write: &KeyWrite) -> Result<(), KeyError> {
    let key = text::decode(&write.key)?;
    let ttl_ms = checked_ttl(write.ttl_ms)?;
    let draft = [&key[..], b":", &random()?].concat();
    let fill = fill(write.kind, &draft, &write.entries)?;
    if fill.is_empty() || (write.kind == RedisKeyType::String && write.entries.len() != 1) {
        return Err(ErrorCode::RequestInvalid.into());
    }

    let mut building = pipe();
    building.atomic();
    for command in fill {
        building.add_command(command);
    }
    building.cmd("PEXPIRE").arg(&draft).arg(DRAFT_TTL_MS);
    if let Err(error) = live.ask_all::<()>(&building).await {
        discard(live, &draft).await;
        return Err(error);
    }

    let mut publishing = pipe();
    publishing.atomic();
    match ttl_ms {
        Some(ttl_ms) => publishing.cmd("PEXPIRE").arg(&draft).arg(ttl_ms),
        None => publishing.cmd("PERSIST").arg(&draft),
    };
    let rename = match write.mode {
        KeyWriteMode::Create => "RENAMENX",
        KeyWriteMode::Replace => "RENAME",
    };
    publishing.cmd(rename).arg(&draft).arg(&key);
    let published = live
        .ask_all::<(i64, redis::Value)>(&publishing)
        .await
        .and_then(|(_, renamed)| match renamed {
            redis::Value::Int(0) => Err(KeyError::Exists),
            _ => Ok(()),
        });
    if published.is_err() {
        discard(live, &draft).await;
    }
    published
}

pub async fn rename(live: &Live, rename: &KeyRename) -> Result<(), KeyError> {
    let (key, to) = (text::decode(&rename.key)?, text::decode(&rename.to)?);
    if rename.overwrite {
        return live.ask(cmd("RENAME").arg(key).arg(to)).await;
    }
    match live.ask(cmd("RENAMENX").arg(key).arg(to)).await? {
        0 => Err(KeyError::Exists),
        _ => Ok(()),
    }
}

pub async fn expire(live: &Live, expiry: &KeyExpiry) -> Result<(), KeyError> {
    let key = text::decode(&expiry.key)?;
    let mut commands = pipe();
    commands.atomic().cmd("EXISTS").arg(&key);
    match checked_ttl(expiry.ttl_ms)? {
        Some(ttl_ms) => commands.cmd("PEXPIRE").arg(&key).arg(ttl_ms),
        None => commands.cmd("PERSIST").arg(&key),
    }
    .ignore();
    match live.ask_all(&commands).await? {
        (0,) => Err(KeyError::NotFound),
        (_,) => Ok(()),
    }
}

pub async fn delete(live: &Live, keys: &[RedisText]) -> Result<Affected, KeyError> {
    if keys.is_empty() {
        return Ok(Affected { affected: 0 });
    }
    let mut unlink = cmd("UNLINK");
    for key in keys {
        unlink.arg(text::decode(key)?);
    }
    let affected = live.ask(&unlink).await?;
    Ok(Affected { affected })
}

pub fn fill(kind: RedisKeyType, key: &[u8], entries: &[RedisEntry]) -> Result<Vec<Cmd>, KeyError> {
    if entries.iter().any(|entry| entry.truncated) {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let name = match kind {
        RedisKeyType::String => "SET",
        RedisKeyType::Hash => "HSET",
        RedisKeyType::List => "RPUSH",
        RedisKeyType::Set => "SADD",
        RedisKeyType::Zset => "ZADD",
        RedisKeyType::Stream => return messages(key, entries),
        RedisKeyType::Other => return Err(KeyError::WrongType),
    };
    entries
        .chunks(ENTRIES_PER_COMMAND)
        .map(|entries| {
            let mut command = cmd(name);
            command.arg(key);
            for entry in entries {
                match kind {
                    RedisKeyType::Hash => {
                        command.arg(field(entry)?);
                    }
                    RedisKeyType::Zset => {
                        command.arg(score(entry)?);
                    }
                    _ => {}
                }
                command.arg(text::decode(&entry.value)?);
            }
            Ok(command)
        })
        .collect()
}

pub fn field(entry: &RedisEntry) -> Result<Vec<u8>, KeyError> {
    text::decode(entry.field.as_ref().ok_or(ErrorCode::RequestInvalid)?)
}

pub fn random() -> Result<[u8; 16], KeyError> {
    let number = getrandom::u64().map_err(|_| ErrorCode::Unexpected)?;
    let mut name = [0; 16];
    name.copy_from_slice(format!("{number:016x}").as_bytes());
    Ok(name)
}

fn messages(key: &[u8], entries: &[RedisEntry]) -> Result<Vec<Cmd>, KeyError> {
    entries
        .chunk_by(|one, next| one.id == next.id)
        .map(|fields| {
            let mut command = cmd("XADD");
            command.arg(key).arg(fields[0].id.as_deref().unwrap_or("*"));
            for entry in fields {
                command.arg(field(entry)?).arg(text::decode(&entry.value)?);
            }
            Ok(command)
        })
        .collect()
}

fn score(entry: &RedisEntry) -> Result<&str, KeyError> {
    entry
        .score
        .as_deref()
        .filter(|score| score.parse().is_ok_and(|score: f64| !score.is_nan()))
        .ok_or_else(|| ErrorCode::RequestInvalid.into())
}

fn checked_ttl(ttl_ms: Option<u64>) -> Result<Option<u64>, KeyError> {
    match ttl_ms {
        Some(ttl_ms) if !(1..=MAX_TTL_MS).contains(&ttl_ms) => {
            Err(ErrorCode::RequestInvalid.into())
        }
        ttl_ms => Ok(ttl_ms),
    }
}

async fn discard(live: &Live, draft: &[u8]) {
    let _ = live.ask::<()>(cmd("UNLINK").arg(draft)).await;
}
