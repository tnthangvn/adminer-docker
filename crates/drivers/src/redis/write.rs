use ig_core::{
    Affected, AppError, ErrorCode, KeyExpiry, KeyRename, KeyWrite, KeyWriteMode, RedisEntry,
    RedisKeyType, RedisText,
};
use redis::{Cmd, cmd};

use super::{link::Live, slot, text};

const ENTRIES_PER_COMMAND: usize = 1000;
const DRAFT_TTL_MS: u64 = 60_000;
const MAX_TTL_MS: u64 = 1 << 53;

pub async fn set(live: &Live, write: &KeyWrite) -> Result<(), AppError> {
    let key = text::decode(&write.key)?;
    let ttl_ms = checked_ttl(write.ttl_ms)?;
    let draft = slot::beside(&key, &random()?);
    let mut building = fill(write.kind, &draft, &write.entries)?;
    if building.is_empty() || (write.kind == RedisKeyType::String && write.entries.len() != 1) {
        return Err(ErrorCode::RequestInvalid.into());
    }

    building.push(expiring(&draft, DRAFT_TTL_MS));
    if let Err(error) = live.transact::<()>(building).await {
        discard(live, &draft).await;
        return Err(error);
    }

    let keep_or_expire = match ttl_ms {
        Some(ttl_ms) => expiring(&draft, ttl_ms),
        None => persisting(&draft),
    };
    let mut rename = cmd(match write.mode {
        KeyWriteMode::Create => "RENAMENX",
        KeyWriteMode::Replace => "RENAME",
    });
    rename.arg(&draft).arg(&key);
    let published = live
        .transact::<(i64, redis::Value)>([keep_or_expire, rename])
        .await
        .and_then(|(_, renamed)| match renamed {
            redis::Value::Int(0) => Err(ErrorCode::KeyExists.into()),
            _ => Ok(()),
        });
    if published.is_err() {
        discard(live, &draft).await;
    }
    published
}

pub async fn rename(live: &Live, rename: &KeyRename) -> Result<(), AppError> {
    let (key, to) = (text::decode(&rename.key)?, text::decode(&rename.to)?);
    if rename.overwrite {
        return live.ask(cmd("RENAME").arg(key).arg(to)).await;
    }
    match live.ask(cmd("RENAMENX").arg(key).arg(to)).await? {
        0 => Err(ErrorCode::KeyExists.into()),
        _ => Ok(()),
    }
}

pub async fn expire(live: &Live, expiry: &KeyExpiry) -> Result<(), AppError> {
    let key = text::decode(&expiry.key)?;
    let is_found = match checked_ttl(expiry.ttl_ms)? {
        Some(ttl_ms) => live.ask(&expiring(&key, ttl_ms)).await?,
        None => live.ask(&persisting(&key)).await? || live.ask(cmd("EXISTS").arg(&key)).await?,
    };
    if is_found {
        Ok(())
    } else {
        Err(ErrorCode::KeyNotFound.into())
    }
}

pub async fn delete(live: &Live, keys: &[RedisText]) -> Result<Affected, AppError> {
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

pub fn fill(kind: RedisKeyType, key: &[u8], entries: &[RedisEntry]) -> Result<Vec<Cmd>, AppError> {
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
        RedisKeyType::Other => return Err(ErrorCode::KeyWrongType.into()),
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

pub fn field(entry: &RedisEntry) -> Result<Vec<u8>, AppError> {
    text::decode(entry.field.as_ref().ok_or(ErrorCode::RequestInvalid)?)
}

pub fn random() -> Result<[u8; 16], AppError> {
    let number = getrandom::u64().map_err(|_| ErrorCode::Unexpected)?;
    let mut name = [0; 16];
    name.copy_from_slice(format!("{number:016x}").as_bytes());
    Ok(name)
}

fn messages(key: &[u8], entries: &[RedisEntry]) -> Result<Vec<Cmd>, AppError> {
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

pub fn score(entry: &RedisEntry) -> Result<&str, AppError> {
    entry
        .score
        .as_deref()
        .filter(|score| score.parse().is_ok_and(|score: f64| !score.is_nan()))
        .ok_or_else(|| ErrorCode::RequestInvalid.into())
}

fn checked_ttl(ttl_ms: Option<u64>) -> Result<Option<u64>, AppError> {
    match ttl_ms {
        Some(ttl_ms) if !(1..=MAX_TTL_MS).contains(&ttl_ms) => {
            Err(ErrorCode::RequestInvalid.into())
        }
        ttl_ms => Ok(ttl_ms),
    }
}

fn expiring(key: &[u8], ttl_ms: u64) -> Cmd {
    let mut command = cmd("PEXPIRE");
    command.arg(key).arg(ttl_ms);
    command
}

fn persisting(key: &[u8]) -> Cmd {
    let mut command = cmd("PERSIST");
    command.arg(key);
    command
}

async fn discard(live: &Live, draft: &[u8]) {
    let _ = live.ask::<()>(cmd("UNLINK").arg(draft)).await;
}
