use std::io::{self, Read};

use bytes::{Buf, Bytes};
use flate2::{Decompress, FlushDecompress, Status};
use ig_core::{AppError, ByteSource};
use lz4_flex::frame::FrameDecoder;
use ruzstd::decoding::StreamingDecoder;
use tokio::{
    select,
    sync::mpsc::{Receiver, Sender, channel},
    task::spawn_blocking,
};

use super::{Compression, damaged, input::Input};

const PART_BYTES: usize = 64 * 1024;
const WAITING_PARTS: usize = 2;

pub struct Block<'b, 's> {
    pieces: Pieces<'b, 's>,
    compression: Compression,
    decoder: Decoder,
}

struct Pieces<'b, 's> {
    input: &'b mut Input<'s>,
    integer_size: u8,
    left: usize,
    is_over: bool,
}

enum Decoder {
    NotStarted,
    Plain(Option<Bytes>),
    Zlib(Box<Zlib>),
    Worker(Worker),
    Finished,
}

struct Zlib {
    state: Decompress,
    waiting: Bytes,
    has_more: bool,
    is_over: bool,
}

struct Worker {
    pieces: Option<Sender<Bytes>>,
    parts: Receiver<io::Result<Bytes>>,
}

struct Feed {
    pieces: Receiver<Bytes>,
    waiting: Bytes,
}

impl<'b, 's> Block<'b, 's> {
    pub fn new(input: &'b mut Input<'s>, integer_size: u8, compression: Compression) -> Self {
        Self {
            pieces: Pieces {
                input,
                integer_size,
                left: 0,
                is_over: false,
            },
            compression,
            decoder: Decoder::NotStarted,
        }
    }

    pub async fn skip(&mut self) -> Result<(), AppError> {
        self.decoder = Decoder::Finished;
        while self.pieces.next().await?.is_some() {}
        Ok(())
    }

    async fn start(&mut self) -> Result<Decoder, AppError> {
        let Some(first) = self.pieces.next().await? else {
            return Ok(Decoder::Finished);
        };
        Ok(match self.compression {
            Compression::None => Decoder::Plain(Some(first)),
            Compression::Zlib => Decoder::Zlib(Box::new(Zlib {
                state: Decompress::new(true),
                waiting: first,
                has_more: false,
                is_over: false,
            })),
            Compression::Lz4 => {
                Decoder::Worker(Worker::start(first, |feed| Ok(FrameDecoder::new(feed))))
            }
            Compression::Zstd => Decoder::Worker(Worker::start(first, |feed| {
                StreamingDecoder::new(feed).map_err(io::Error::other)
            })),
        })
    }
}

#[async_trait::async_trait]
impl ByteSource for Block<'_, '_> {
    async fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        if let Decoder::NotStarted = self.decoder {
            self.decoder = self.start().await?;
        }
        let part = match &mut self.decoder {
            Decoder::Plain(first) => match first.take() {
                Some(first) => Some(first),
                None => self.pieces.next().await?,
            },
            Decoder::Zlib(zlib) => zlib.next(&mut self.pieces).await?,
            Decoder::Worker(worker) => worker.next(&mut self.pieces).await?,
            Decoder::NotStarted | Decoder::Finished => None,
        };
        if part.is_none() {
            self.decoder = Decoder::Finished;
            if self.pieces.next().await?.is_some() {
                return Err(damaged("the compressed data goes on after its end"));
            }
        }
        Ok(part)
    }
}

impl Pieces<'_, '_> {
    async fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        if self.is_over {
            return Ok(None);
        }
        if self.left == 0 {
            let length = self.input.integer(self.integer_size).await?;
            self.left = usize::try_from(length)
                .map_err(|_| damaged("the length of a piece of data is out of range"))?;
            if self.left == 0 {
                self.is_over = true;
                return Ok(None);
            }
        }
        let piece = self.input.part(self.left.min(PART_BYTES)).await?;
        self.left -= piece.len();
        Ok(Some(piece))
    }
}

impl Zlib {
    async fn next(&mut self, pieces: &mut Pieces<'_, '_>) -> Result<Option<Bytes>, AppError> {
        let mut part = Vec::with_capacity(PART_BYTES);
        while !self.is_over {
            if self.waiting.is_empty() && !self.has_more {
                match pieces.next().await? {
                    Some(piece) => self.waiting = piece,
                    None => return Err(damaged("the compressed data ends too early")),
                }
            }
            let read_before = self.state.total_in();
            let status = self
                .state
                .decompress_vec(&self.waiting, &mut part, FlushDecompress::None)
                .map_err(|error| damaged(format!("the compressed data is damaged: {error}")))?;
            let read = self.state.total_in() - read_before;
            self.waiting.advance(read as usize);
            self.has_more = part.len() == part.capacity();
            self.is_over = status == Status::StreamEnd;
            if !part.is_empty() {
                return Ok(Some(part.into()));
            }
        }
        Ok(None)
    }
}

impl Worker {
    fn start<D: Read>(
        first: Bytes,
        decoder: impl FnOnce(Feed) -> io::Result<D> + Send + 'static,
    ) -> Self {
        let (pieces, waiting_pieces) = channel(WAITING_PARTS);
        let (sender, parts) = channel(WAITING_PARTS);
        spawn_blocking(move || {
            let feed = Feed {
                pieces: waiting_pieces,
                waiting: first,
            };
            if let Err(error) = decode(feed, decoder, &sender) {
                let _ = sender.blocking_send(Err(error));
            }
        });
        Self {
            pieces: Some(pieces),
            parts,
        }
    }

    async fn next(&mut self, pieces: &mut Pieces<'_, '_>) -> Result<Option<Bytes>, AppError> {
        loop {
            let free_place = async {
                match self.pieces.clone() {
                    Some(sender) => sender.reserve_owned().await,
                    None => std::future::pending().await,
                }
            };
            select! {
                biased;
                part = self.parts.recv() => {
                    let part = part.transpose();
                    return part.map_err(|error| {
                        damaged(format!("the compressed data is damaged: {error}"))
                    });
                }
                place = free_place => match place {
                    Ok(place) => match pieces.next().await? {
                        Some(piece) => drop(place.send(piece)),
                        None => self.pieces = None,
                    },
                    Err(_) => self.pieces = None,
                },
            }
        }
    }
}

fn decode<D: Read>(
    feed: Feed,
    decoder: impl FnOnce(Feed) -> io::Result<D>,
    parts: &Sender<io::Result<Bytes>>,
) -> io::Result<()> {
    let mut decoder = decoder(feed)?;
    loop {
        let mut part = vec![0; PART_BYTES];
        let length = decoder.read(&mut part)?;
        if length == 0 {
            return Ok(());
        }
        part.truncate(length);
        if parts.blocking_send(Ok(part.into())).is_err() {
            return Ok(());
        }
    }
}

impl Read for Feed {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.waiting.is_empty() {
            match self.pieces.blocking_recv() {
                Some(piece) => self.waiting = piece,
                None => return Err(io::Error::other("it ends too early")),
            }
        }
        let length = buffer.len().min(self.waiting.len());
        self.waiting.copy_to_slice(&mut buffer[..length]);
        Ok(length)
    }
}
