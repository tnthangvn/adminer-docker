use std::{
    io::{self, Write},
    mem,
};

use async_trait::async_trait;
use axum::body::{Body, BodyDataStream, Bytes};
use flate2::write::MultiGzDecoder;
use futures_util::{StreamExt, stream::Fuse};
use ig_core::{AppError, ByteSource, ErrorCode};

const GZIP_START: &[u8] = b"\x1f\x8b";
const DECODED_AT_ONCE: usize = 8 * 1024;

pub struct Upload {
    body: Fuse<BodyDataStream>,
    format: Format,
}

enum Format {
    Unknown,
    Plain,
    Gzip(Box<Gunzip>),
}

struct Gunzip {
    decoder: MultiGzDecoder<Vec<u8>>,
    waiting: Bytes,
}

impl Upload {
    pub fn new(body: Body) -> Self {
        Self {
            body: body.into_data_stream().fuse(),
            format: Format::Unknown,
        }
    }

    pub async fn discard_rest(mut self) {
        while let Some(Ok(_)) = self.body.next().await {}
    }

    async fn recognise(&mut self) -> Result<Bytes, AppError> {
        let mut start = Vec::new();
        while start.len() < GZIP_START.len()
            && let Some(chunk) = receive(&mut self.body).await?
        {
            start.extend_from_slice(&chunk);
        }
        if !start.starts_with(GZIP_START) {
            self.format = Format::Plain;
            return Ok(start.into());
        }
        self.format = Format::Gzip(Box::new(Gunzip {
            decoder: MultiGzDecoder::new(Vec::new()),
            waiting: start.into(),
        }));
        Ok(Bytes::new())
    }
}

#[async_trait]
impl ByteSource for Upload {
    async fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        match &mut self.format {
            Format::Unknown => self.recognise().await.map(Some),
            Format::Plain => receive(&mut self.body).await,
            Format::Gzip(gunzip) => gunzip.next(&mut self.body).await,
        }
    }
}

impl Gunzip {
    async fn next(&mut self, body: &mut Fuse<BodyDataStream>) -> Result<Option<Bytes>, AppError> {
        loop {
            if self.waiting.is_empty() {
                let Some(chunk) = receive(body).await? else {
                    let finished = self.decoder.try_finish().map_err(damaged);
                    let text = mem::take(self.decoder.get_mut());
                    if text.is_empty() {
                        return finished.map(|()| None);
                    }
                    return Ok(Some(text.into()));
                };
                self.waiting = chunk;
            }
            let part = self
                .waiting
                .split_to(self.waiting.len().min(DECODED_AT_ONCE));
            self.decoder.write_all(&part).map_err(damaged)?;
            let text = mem::take(self.decoder.get_mut());
            if !text.is_empty() {
                return Ok(Some(text.into()));
            }
        }
    }
}

async fn receive(body: &mut Fuse<BodyDataStream>) -> Result<Option<Bytes>, AppError> {
    let chunk = body.next().await.transpose();
    chunk.map_err(|_| unreadable("the upload was cut off"))
}

fn damaged(error: io::Error) -> AppError {
    unreadable(&format!("the gzip data is damaged: {error}"))
}

fn unreadable(message: &str) -> AppError {
    AppError::with_message(ErrorCode::ImportUnreadable, message)
}
