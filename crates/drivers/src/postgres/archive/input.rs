use bytes::{Buf, Bytes};
use ig_core::{AppError, ByteSource};

use super::damaged;

pub struct Input<'a> {
    source: &'a mut dyn ByteSource,
    waiting: Bytes,
    pub is_cut_off: bool,
}

impl<'a> Input<'a> {
    pub fn new(source: &'a mut dyn ByteSource) -> Self {
        Self {
            source,
            waiting: Bytes::new(),
            is_cut_off: false,
        }
    }

    pub async fn byte_or_end(&mut self) -> Result<Option<u8>, AppError> {
        Ok(if self.fill().await? {
            Some(self.waiting.get_u8())
        } else {
            None
        })
    }

    pub async fn byte(&mut self) -> Result<u8, AppError> {
        match self.byte_or_end().await? {
            Some(byte) => Ok(byte),
            None => Err(self.cut_off()),
        }
    }

    pub async fn part(&mut self, at_most: usize) -> Result<Bytes, AppError> {
        if !self.fill().await? {
            return Err(self.cut_off());
        }
        Ok(self.waiting.split_to(at_most.min(self.waiting.len())))
    }

    pub async fn bytes(&mut self, length: usize) -> Result<Vec<u8>, AppError> {
        let mut bytes = Vec::new();
        while bytes.len() < length {
            let part = self.part(length - bytes.len()).await?;
            bytes.extend_from_slice(&part);
        }
        Ok(bytes)
    }

    pub async fn skip(&mut self, mut length: usize) -> Result<(), AppError> {
        while length > 0 {
            length -= self.part(length).await?.len();
        }
        Ok(())
    }

    pub async fn integer(&mut self, size: u8) -> Result<i32, AppError> {
        let is_negative = self.byte().await? != 0;
        let mut value: i64 = 0;
        for place in 0..size {
            let byte = i64::from(self.byte().await?);
            if byte != 0 {
                if place >= 4 {
                    return Err(damaged("a number is out of range"));
                }
                value |= byte << (8 * place);
            }
        }
        let value = if is_negative { -value } else { value };
        i32::try_from(value).map_err(|_| damaged("a number is out of range"))
    }

    async fn fill(&mut self) -> Result<bool, AppError> {
        while self.waiting.is_empty() {
            match self.source.next().await {
                Ok(Some(chunk)) => self.waiting = chunk,
                Ok(None) => return Ok(false),
                Err(error) => {
                    self.is_cut_off = true;
                    return Err(error);
                }
            }
        }
        Ok(true)
    }

    fn cut_off(&mut self) -> AppError {
        self.is_cut_off = true;
        damaged("the file ends too early")
    }
}
