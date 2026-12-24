use std::time::Instant;

use ig_core::{AppError, ErrorCode, KeyContent, KeyRead, RedisEntry, RedisKeyType};
use redis::cmd;

use super::{
    keys::{MAX_LIMIT, TIME_BUDGET, describe, next_cursor, parse_cursor},
    link::Live,
    text,
};

type Page = (Vec<RedisEntry>, Option<String>);

struct Reader<'a> {
    live: &'a Live,
    key: Vec<u8>,
    cursor: Option<&'a str>,
    limit: u32,
    text_limit: usize,
}

pub async fn get(live: &Live, read: &KeyRead) -> Result<KeyContent, AppError> {
    let key = [text::decode(&read.key)?];
    let described = describe(live, &key)
        .await?
        .pop()
        .ok_or(ErrorCode::KeyNotFound)?;
    let [key] = key;
    let reader = Reader {
        live,
        key,
        cursor: read.cursor.as_deref(),
        limit: read.limit.clamp(1, MAX_LIMIT),
        text_limit: read.text_limit.max(1) as usize,
    };
    let (length, (entries, cursor)) = match described.kind {
        RedisKeyType::String => (reader.length("STRLEN").await?, reader.string().await?),
        RedisKeyType::Hash => (reader.length("HLEN").await?, reader.hash().await?),
        RedisKeyType::List => reader.list().await?,
        RedisKeyType::Set => (reader.length("SCARD").await?, reader.set().await?),
        RedisKeyType::Zset => reader.zset().await?,
        RedisKeyType::Stream => (reader.length("XLEN").await?, reader.stream().await?),
        RedisKeyType::Other => Default::default(),
    };
    Ok(KeyContent {
        key: described,
        length,
        entries,
        cursor,
    })
}

impl Reader<'_> {
    async fn length(&self, command: &str) -> Result<u64, AppError> {
        self.live.ask(cmd(command).arg(&self.key)).await
    }

    async fn string(&self) -> Result<Page, AppError> {
        let value: Vec<u8> = self
            .live
            .ask(cmd("GETRANGE").arg(&self.key).arg(0).arg(self.text_limit))
            .await?;
        Ok((vec![self.entry(None, &value)], None))
    }

    async fn hash(&self) -> Result<Page, AppError> {
        let (parts, cursor) = self.scan("HSCAN", 2).await?;
        let entries = parts
            .as_chunks()
            .0
            .iter()
            .map(|[field, value]| self.entry(Some(field), value))
            .collect();
        Ok((entries, cursor))
    }

    async fn set(&self) -> Result<Page, AppError> {
        let (members, cursor) = self.scan("SSCAN", 1).await?;
        let entries = members
            .iter()
            .map(|member| self.entry(None, member))
            .collect();
        Ok((entries, cursor))
    }

    async fn list(&self) -> Result<(u64, Page), AppError> {
        let length = self.length("LLEN").await?;
        let (start, stop) = self.range()?;
        let values: Vec<Vec<u8>> = self
            .live
            .ask(cmd("LRANGE").arg(&self.key).arg(start).arg(stop))
            .await?;
        let entries = values
            .iter()
            .zip(start..)
            .map(|(value, index)| self.entry(Some(index.to_string().as_bytes()), value))
            .collect();
        Ok((length, (entries, self.next_range(stop, length))))
    }

    async fn zset(&self) -> Result<(u64, Page), AppError> {
        let length = self.length("ZCARD").await?;
        let (start, stop) = self.range()?;
        let members: Vec<(Vec<u8>, String)> = self
            .live
            .ask(
                cmd("ZRANGE")
                    .arg(&self.key)
                    .arg(start)
                    .arg(stop)
                    .arg("WITHSCORES"),
            )
            .await?;
        let entries = members
            .into_iter()
            .map(|(member, score)| RedisEntry {
                score: Some(score),
                ..self.entry(None, &member)
            })
            .collect();
        Ok((length, (entries, self.next_range(stop, length))))
    }

    async fn stream(&self) -> Result<Page, AppError> {
        let start = match self.cursor {
            Some(last) => following(last).ok_or(ErrorCode::RequestInvalid)?,
            None => "-".to_owned(),
        };
        let messages: Vec<(String, Vec<Vec<u8>>)> = self
            .live
            .ask(
                cmd("XRANGE")
                    .arg(&self.key)
                    .arg(start)
                    .arg("+")
                    .arg("COUNT")
                    .arg(self.limit),
            )
            .await?;
        let cursor = messages
            .last()
            .filter(|_| messages.len() == self.limit as usize)
            .map(|(id, _)| id.clone());
        let entries = messages
            .iter()
            .flat_map(|(id, fields)| {
                fields
                    .as_chunks()
                    .0
                    .iter()
                    .map(|[field, value]| RedisEntry {
                        id: Some(id.clone()),
                        ..self.entry(Some(field), value)
                    })
            })
            .collect();
        Ok((entries, cursor))
    }

    async fn scan(
        &self,
        command: &str,
        parts_per_entry: usize,
    ) -> Result<(Vec<Vec<u8>>, Option<String>), AppError> {
        let started = Instant::now();
        let mut cursor = parse_cursor(self.cursor)?;
        let mut parts = Vec::new();
        loop {
            let (next, batch): (u64, Vec<Vec<u8>>) = self
                .live
                .ask(
                    cmd(command)
                        .arg(&self.key)
                        .arg(cursor)
                        .arg("COUNT")
                        .arg(self.limit),
                )
                .await?;
            parts.extend(batch);
            cursor = next;
            if cursor == 0
                || parts.len() >= self.limit as usize * parts_per_entry
                || started.elapsed() >= TIME_BUDGET
            {
                return Ok((parts, next_cursor(cursor)));
            }
        }
    }

    fn range(&self) -> Result<(u64, u64), AppError> {
        let start = parse_cursor(self.cursor)?;
        Ok((start, start.saturating_add(u64::from(self.limit) - 1)))
    }

    fn next_range(&self, stop: u64, length: u64) -> Option<String> {
        (stop.saturating_add(1) < length).then(|| (stop + 1).to_string())
    }

    fn entry(&self, field: Option<&[u8]>, value: &[u8]) -> RedisEntry {
        let (value, truncated) = text::clip(value, self.text_limit);
        RedisEntry {
            field: field.map(text::encode),
            value,
            score: None,
            id: None,
            truncated,
        }
    }
}

fn following(id: &str) -> Option<String> {
    let (time, sequence) = id.split_once('-')?;
    let (time, sequence): (u64, u64) = (time.parse().ok()?, sequence.parse().ok()?);
    Some(match sequence.checked_add(1) {
        Some(sequence) => format!("{time}-{sequence}"),
        None => format!("{}-0", time.checked_add(1)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_following_stream_id() {
        assert_eq!(following("5-1").as_deref(), Some("5-2"));
        assert_eq!(following("5-18446744073709551615").as_deref(), Some("6-0"));
        assert_eq!(following("5"), None);
        assert_eq!(following("a-b"), None);
    }
}
