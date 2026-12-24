use std::io;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, Tag, UnboundKey};

use crate::StoreError;

pub const KEY_LEN: usize = 32;
const PREFIX: &str = "enc:v1:";

pub fn random<const LEN: usize>() -> io::Result<[u8; LEN]> {
    let mut bytes = [0; LEN];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes)
}

pub fn encrypt(key: &[u8; KEY_LEN], mut data: Vec<u8>) -> Result<String, StoreError> {
    let iv: [u8; NONCE_LEN] = random()?;
    let tag = cipher(key)?
        .seal_in_place_separate_tag(Nonce::assume_unique_for_key(iv), Aad::empty(), &mut data)
        .map_err(|_| io::Error::other("encryption failed"))?;

    Ok(format!(
        "{PREFIX}{}:{}:{}",
        URL_SAFE_NO_PAD.encode(iv),
        URL_SAFE_NO_PAD.encode(tag),
        URL_SAFE_NO_PAD.encode(data)
    ))
}

pub fn decrypt(key: &[u8; KEY_LEN], sealed: &[u8]) -> Result<Vec<u8>, StoreError> {
    let (iv, tag, mut data) = parse(sealed).ok_or(StoreError::Unreadable)?;
    cipher(key)?
        .open_in_place_separate_tag(
            Nonce::assume_unique_for_key(iv),
            Aad::empty(),
            tag,
            &mut data,
            0..,
        )
        .map_err(|_| StoreError::Unreadable)?;
    Ok(data)
}

fn cipher(key: &[u8; KEY_LEN]) -> Result<LessSafeKey, StoreError> {
    UnboundKey::new(&AES_256_GCM, key)
        .map(LessSafeKey::new)
        .map_err(|_| StoreError::Unreadable)
}

fn parse(sealed: &[u8]) -> Option<([u8; NONCE_LEN], Tag, Vec<u8>)> {
    let sealed = std::str::from_utf8(sealed).ok()?.strip_prefix(PREFIX)?;
    let (iv, rest) = sealed.split_once(':')?;
    let (tag, data) = rest.split_once(':')?;
    let decode = |part: &str| URL_SAFE_NO_PAD.decode(part).ok();

    Some((
        decode(iv)?.try_into().ok()?,
        decode(tag)?.as_slice().try_into().ok()?,
        decode(data)?,
    ))
}
