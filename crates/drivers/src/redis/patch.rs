use std::collections::HashSet;

use ig_core::{Affected, ErrorCode, KeyError, KeyPatch, RedisEntry, RedisKeyType};
use redis::{Cmd, Value, cmd, pipe};

use super::{
    keys::key_type,
    link::Live,
    text,
    write::{field, fill, random},
};

const ATTEMPTS: usize = 3;

struct Change {
    put: Vec<Cmd>,
    remove: Vec<Cmd>,
}

pub async fn apply(live: &Live, patch: &KeyPatch) -> Result<Affected, KeyError> {
    let key = text::decode(&patch.key)?;
    if patch.put.is_empty() && patch.remove.is_empty() {
        return Ok(Affected { affected: 0 });
    }
    for _ in 0..ATTEMPTS {
        live.ask::<()>(cmd("WATCH").arg(&key)).await?;
        let kind: String = live.ask(cmd("TYPE").arg(&key)).await?;
        let change = match key_type(&kind) {
            _ if kind == "none" => return Err(KeyError::NotFound),
            RedisKeyType::List => change_list(live, &key, patch).await?,
            kind => change_members(kind, &key, patch)?,
        };
        let put_commands = change.put.len();
        let mut commands = pipe();
        commands.atomic();
        for command in change.put.into_iter().chain(change.remove) {
            commands.add_command(command);
        }
        if let Some(replies) = live.ask_all::<Option<Vec<Value>>>(&commands).await? {
            let removed = replies[put_commands..].iter().map(|reply| match reply {
                Value::Int(count) => count.unsigned_abs(),
                _ => 0,
            });
            return Ok(Affected {
                affected: patch.put.len() as u64 + removed.sum::<u64>(),
            });
        }
    }
    Err(ErrorCode::RowChanged.into())
}

fn change_members(kind: RedisKeyType, key: &[u8], patch: &KeyPatch) -> Result<Change, KeyError> {
    let identity = |entry: &RedisEntry| match kind {
        RedisKeyType::Hash => field(entry),
        RedisKeyType::Stream => Ok(entry.id.clone().ok_or(ErrorCode::RequestInvalid)?.into()),
        _ if entry.truncated => Err(ErrorCode::RequestInvalid.into()),
        _ => text::decode(&entry.value),
    };
    let command = match kind {
        RedisKeyType::String => {
            let ([entry], []) = (&patch.put[..], &patch.remove[..]) else {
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
        RedisKeyType::List | RedisKeyType::Other => return Err(KeyError::WrongType),
    };
    let put = fill(kind, key, &patch.put)?;
    let removed = patch
        .remove
        .iter()
        .map(identity)
        .collect::<Result<HashSet<_>, _>>()?;
    let kept = if kind == RedisKeyType::Stream {
        if !removed.is_empty() && patch.put.iter().any(|entry| entry.id.is_some()) {
            return Err(ErrorCode::RequestInvalid.into());
        }
        HashSet::new()
    } else {
        patch
            .put
            .iter()
            .map(identity)
            .collect::<Result<HashSet<_>, _>>()?
    };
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

async fn change_list(live: &Live, key: &[u8], patch: &KeyPatch) -> Result<Change, KeyError> {
    let (replaced, added): (Vec<_>, Vec<_>) = patch
        .put
        .iter()
        .cloned()
        .partition(|entry| entry.field.is_some());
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
    if patch.remove.is_empty() {
        return Ok(Change {
            put,
            remove: Vec::new(),
        });
    }

    let mark = random()?;
    let mut doomed = HashSet::new();
    for entry in &patch.remove {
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

fn index(entry: &RedisEntry) -> Result<u64, KeyError> {
    std::str::from_utf8(&field(entry)?)
        .ok()
        .and_then(|index| index.parse().ok())
        .ok_or_else(|| ErrorCode::RequestInvalid.into())
}
