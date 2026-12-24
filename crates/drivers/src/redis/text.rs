use base64::{Engine, prelude::BASE64_STANDARD};
use ig_core::{ErrorCode, KeyError, RedisEncoding, RedisText};

pub fn encode(bytes: &[u8]) -> RedisText {
    match std::str::from_utf8(bytes) {
        Ok(text) => RedisText {
            text: text.to_owned(),
            encoding: RedisEncoding::Utf8,
        },
        Err(_) => RedisText {
            text: BASE64_STANDARD.encode(bytes),
            encoding: RedisEncoding::Base64,
        },
    }
}

pub fn decode(text: &RedisText) -> Result<Vec<u8>, KeyError> {
    match text.encoding {
        RedisEncoding::Utf8 => Ok(text.text.clone().into_bytes()),
        RedisEncoding::Base64 => BASE64_STANDARD
            .decode(&text.text)
            .map_err(|_| ErrorCode::RequestInvalid.into()),
    }
}

pub fn clip(bytes: &[u8], limit: usize) -> (RedisText, bool) {
    if bytes.len() <= limit {
        return (encode(bytes), false);
    }
    let kept = &bytes[..limit];
    let whole = match std::str::from_utf8(kept) {
        Err(error) if error.error_len().is_none() => &kept[..error.valid_up_to()],
        _ => kept,
    };
    (encode(whole), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_binary_bytes() {
        for bytes in [&b"plain"[..], "tiếng Việt".as_bytes(), b"\xff\x00\x01", b""] {
            assert_eq!(decode(&encode(bytes)).unwrap(), bytes);
        }
        assert_eq!(encode(b"\xff").encoding, RedisEncoding::Base64);
        let broken = RedisText {
            text: "not base64!".to_owned(),
            encoding: RedisEncoding::Base64,
        };
        assert_eq!(decode(&broken), Err(ErrorCode::RequestInvalid.into()));
    }

    #[test]
    fn clips_between_characters() {
        assert_eq!(clip(b"abc", 3), (encode(b"abc"), false));
        assert_eq!(clip(b"abcd", 3), (encode(b"abc"), true));
        assert_eq!(clip("aế".as_bytes(), 3), (encode(b"a"), true));
        assert_eq!(clip(b"\xff\xfe\xfd", 2), (encode(b"\xff\xfe"), true));
    }
}
