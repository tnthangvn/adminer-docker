use std::collections::HashSet;

use ig_core::{Affected, AppError, ErrorCode, KeyPatch, RedisEntry, RedisKeyType};
use redis::{Cmd, Value, cmd, pipe};

use super::{
    keys::key_type,
    link::Live,
    text,
    write::{field, fill, random, score},
};

const ATTEMPTS: usize = 3;

struct Change {
    put: Vec<Cmd>,
    remove: Vec<Cmd>,
}

pub async fn apply(live: &Live, patch: &KeyPatch) -> Result<Affected, AppError> {
    let key = text::decode(&patch.key)?;
    let put = [&patch.put[..], &patch.add].concat();
    if put.is_empty() && patch.remove.is_empty() {
        return Ok(Affected { affected: 0 });
    }
    for _ in 0..ATTEMPTS {
        live.ask::<()>(cmd("WATCH").arg(&key)).await?;
        let kind: String = live.ask(cmd("TYPE").arg(&key)).await?;
        if kind == "none" {
            return Err(ErrorCode::KeyNotFound.into());
        }
        let kind = key_type(&kind);
        require_unchanged(live, kind, &key, patch).await?;
        if !patch.add.is_empty() {
            refuse_existing(live, kind, &key, patch).await?;
        }
        let mut change = match kind {
            RedisKeyType::List => change_list(live, &key, &put, &patch.remove).await?,
            kind => change_members(kind, &key, &put, &patch.remove)?,
        };
        if kind == RedisKeyType::Hash && !patch.put.is_empty() {
            let expiries = field_expiries(live, &key, &patch.put).await?;
            change.put.extend(expiries);
        }
        let put_commands = change.put.len();
        let commands = change.put.into_iter().chain(change.remove);
        if let Some(replies) = live.transact::<Option<Vec<Value>>>(commands).await? {
            let removed = replies[put_commands..].iter().map(|reply| match reply {
                Value::Int(count) => count.unsigned_abs(),
                _ => 0,
            });
            return Ok(Affected {
                affected: put.len() as u64 + removed.sum::<u64>(),
            });
        }
    }
    Err(ErrorCode::RowChanged.into())
}

async fn require_unchanged(
    live: &Live,
    kind: RedisKeyType,
    key: &[u8],
    patch: &KeyPatch,
) -> Result<(), AppError> {
    if patch.original.iter().any(|entry| entry.truncated) {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let seen = identities(kind, &patch.original)?;
    for entry in &patch.put {
        let replaces = match kind {
            RedisKeyType::String | RedisKeyType::Hash | RedisKeyType::Zset => true,
            RedisKeyType::List => entry.field.is_some(),
            RedisKeyType::Set | RedisKeyType::Stream | RedisKeyType::Other => false,
        };
        if replaces && !seen.contains(&identity(kind, entry)?) {
            return Err(ErrorCode::RequestInvalid.into());
        }
    }
    if patch.original.is_empty() {
        return Ok(());
    }

    let mut questions = pipe();
    for entry in &patch.original {
        let question = match kind {
            RedisKeyType::String => "GETRANGE",
            RedisKeyType::Hash => "HGET",
            RedisKeyType::List => "LINDEX",
            RedisKeyType::Set => "SISMEMBER",
            RedisKeyType::Zset => "ZSCORE",
            RedisKeyType::Stream | RedisKeyType::Other => {
                return Err(ErrorCode::RequestInvalid.into());
            }
        };
        questions.cmd(question).arg(key);
        if kind == RedisKeyType::String {
            questions.arg(0).arg(text::decode(&entry.value)?.len());
        } else {
            questions.arg(identity(kind, entry)?);
        }
    }
    let answers: Vec<Value> = live.ask_all(&questions).await?;
    for (entry, answer) in patch.original.iter().zip(&answers) {
        let is_same = match (kind, answer) {
            (RedisKeyType::Set, answer) => *answer == Value::Int(1),
            (RedisKeyType::Zset, Value::BulkString(now)) => {
                let now = std::str::from_utf8(now).ok();
                let now = now.and_then(|score| score.parse::<f64>().ok());
                now.is_some() && now == score(entry)?.parse().ok()
            }
            (_, Value::BulkString(now)) => *now == text::decode(&entry.value)?,
            _ => false,
        };
        if !is_same {
            return Err(ErrorCode::RowChanged.into());
        }
    }
    Ok(())
}

async fn field_expiries(
    live: &Live,
    key: &[u8],
    entries: &[RedisEntry],
) -> Result<Vec<Cmd>, AppError> {
    let names: Vec<_> = entries.iter().map(field).collect::<Result<_, _>>()?;
    let mut question = cmd("HPTTL");
    question.arg(key).arg("FIELDS").arg(names.len()).arg(&names);
    let left: Vec<i64> = live.ask_if_known(&question).await?.unwrap_or_default();
    let expiring = names.iter().zip(left).filter(|(_, left_ms)| *left_ms >= 0);
    let restore = |(name, left_ms)| {
        let mut command = cmd("HPEXPIRE");
        command.arg(key).arg(left_ms).arg("FIELDS").arg(1).arg(name);
        command
    };
    Ok(expiring.map(restore).collect())
}

async fn refuse_existing(
    live: &Live,
    kind: RedisKeyType,
    key: &[u8],
    patch: &KeyPatch,
) -> Result<(), AppError> {
    let question = match kind {
        RedisKeyType::Hash => "HEXISTS",
        RedisKeyType::Set => "SISMEMBER",
        RedisKeyType::Zset => "ZSCORE",
        RedisKeyType::Stream => return Ok(()),
        RedisKeyType::List if patch.add.iter().all(|entry| entry.field.is_none()) => return Ok(()),
        RedisKeyType::List | RedisKeyType::String => {
            return Err(ErrorCode::RequestInvalid.into());
        }
        RedisKeyType::Other => return Err(ErrorCode::KeyWrongType.into()),
    };
    let mut written = identities(kind, &patch.put)?;
    let mut questions = pipe();
    for entry in &patch.add {
        let member = identity(kind, entry)?;
        questions.cmd(question).arg(key).arg(&member);
        if !written.insert(member) {
            return Err(ErrorCode::RequestInvalid.into());
        }
    }
    let answers: Vec<Value> = live.ask_all(&questions).await?;
    let is_free = |answer: &Value| matches!(answer, Value::Nil | Value::Int(0));
    if answers.iter().all(is_free) {
        Ok(())
    } else {
        Err(ErrorCode::KeyFieldExists.into())
    }
}

fn identity(kind: RedisKeyType, entry: &RedisEntry) -> Result<Vec<u8>, AppError> {
    match kind {
        RedisKeyType::String => Ok(Vec::new()),
        RedisKeyType::Hash | RedisKeyType::List => field(entry),
        RedisKeyType::Stream => Ok(entry.id.clone().ok_or(ErrorCode::RequestInvalid)?.into()),
        _ if entry.truncated => Err(ErrorCode::RequestInvalid.into()),
        _ => text::decode(&entry.value),
    }
}

fn identities(kind: RedisKeyType, entries: &[RedisEntry]) -> Result<HashSet<Vec<u8>>, AppError> {
    entries.iter().map(|entry| identity(kind, entry)).collect()
}

fn change_members(
    kind: RedisKeyType,
    key: &[u8],
    put: &[RedisEntry],
    remove: &[RedisEntry],
) -> Result<Change, AppError> {
    let command = match kind {
        RedisKeyType::String => {
            let ([entry], []) = (put, remove) else {
                return Err(ErrorCode::RequestInvalid.into());
            };
            let mut put = fill(kind, key, std::slice::from_ref(entry))?;
            put[0].arg("KEEPTTL");
            return Ok(Change {
                put,
                remove: Vec::new(),
            });
        }
        RedisKeyType::Hash => "HDEL",
        RedisKeyType::Set => "SREM",
        RedisKeyType::Zset => "ZREM",
        RedisKeyType::Stream => "XDEL",
        RedisKeyType::List | RedisKeyType::Other => return Err(ErrorCode::KeyWrongType.into()),
    };
    let removed = identities(kind, remove)?;
    let kept = if kind == RedisKeyType::Stream {
        if !removed.is_empty() && put.iter().any(|entry| entry.id.is_some()) {
            return Err(ErrorCode::RequestInvalid.into());
        }
        HashSet::new()
    } else {
        identities(kind, put)?
    };
    let put = fill(kind, key, put)?;
    let mut remove = cmd(command);
    remove.arg(key);
    let mut removed = removed.difference(&kept).peekable();
    let has_removals = removed.peek().is_some();
    for member in removed {
        remove.arg(member);
    }
    Ok(Change {
        put,
        remove: has_removals.then_some(remove).into_iter().collect(),
    })
}

async fn change_list(
    live: &Live,
    key: &[u8],
    put: &[RedisEntry],
    remove: &[RedisEntry],
) -> Result<Change, AppError> {
    let (replaced, added): (Vec<_>, Vec<_>) =
        put.iter().cloned().partition(|entry| entry.field.is_some());
    let length: u64 = live.ask(cmd("LLEN").arg(key)).await?;
    let mut put = Vec::new();
    for entry in &replaced {
        if entry.truncated {
            return Err(ErrorCode::RequestInvalid.into());
        }
        let index = index(entry)?;
        if index >= length {
            return Err(ErrorCode::RowChanged.into());
        }
        let mut set = cmd("LSET");
        set.arg(key).arg(index).arg(text::decode(&entry.value)?);
        put.push(set);
    }
    put.extend(fill(RedisKeyType::List, key, &added)?);
    if remove.is_empty() {
        return Ok(Change {
            put,
            remove: Vec::new(),
        });
    }

    let mark = random()?;
    let mut doomed = HashSet::new();
    for entry in remove {
        let index = index(entry)?;
        let current: Option<Vec<u8>> = live.ask(cmd("LINDEX").arg(key).arg(index)).await?;
        let expected = text::decode(&entry.value)?;
        let is_same = current.is_some_and(|current| {
            current == expected || (entry.truncated && current.starts_with(&expected))
        });
        if !is_same {
            return Err(ErrorCode::RowChanged.into());
        }
        if doomed.insert(index) {
            let mut set = cmd("LSET");
            set.arg(key).arg(index).arg(&mark);
            put.push(set);
        }
    }
    let mut remove = cmd("LREM");
    remove.arg(key).arg(0).arg(&mark);
    Ok(Change {
        put,
        remove: vec![remove],
    })
}

fn index(entry: &RedisEntry) -> Result<u64, AppError> {
    std::str::from_utf8(&field(entry)?)
        .ok()
        .and_then(|index| index.parse().ok())
        .ok_or_else(|| ErrorCode::RequestInvalid.into())
}
