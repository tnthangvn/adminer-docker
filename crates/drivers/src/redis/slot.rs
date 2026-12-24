const SLOTS: u16 = 16_384;

pub fn beside(key: &[u8], suffix: &[u8]) -> Vec<u8> {
    let wanted = slot(key);
    (0u64..)
        .map(|number| [key, b":", suffix, format!("{{{number}}}").as_bytes()].concat())
        .find(|name| slot(name) == wanted)
        .unwrap_or_default()
}

fn slot(key: &[u8]) -> u16 {
    checksum(hash_tag(key).unwrap_or(key)) % SLOTS
}

fn hash_tag(key: &[u8]) -> Option<&[u8]> {
    let start = key.iter().position(|byte| *byte == b'{')? + 1;
    let length = key[start..].iter().position(|byte| *byte == b'}')?;
    (length > 0).then(|| &key[start..start + length])
}

fn checksum(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |sum, byte| {
        (0..8).fold(sum ^ (u16::from(*byte) << 8), |sum, _| {
            let shifted = sum << 1;
            if sum & 0x8000 == 0 {
                shifted
            } else {
                shifted ^ 0x1021
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_slot_like_a_cluster() {
        for (key, expected) in [
            ("123456789", 12_739),
            ("foo", 12_182),
            ("bar", 5_061),
            ("foo{bar}{zap}", 5_061),
            ("foo{}{bar}", 8_363),
        ] {
            assert_eq!(slot(key.as_bytes()), expected, "{key}");
        }
    }

    #[test]
    fn names_a_key_in_the_same_slot() {
        for key in ["", "a", "a:{b}:c", "a}b", "{}a", "a{b", "a{}{b}", "ấ"] {
            let name = beside(key.as_bytes(), b"0123456789abcdef");
            assert!(name.starts_with(key.as_bytes()), "{key}");
            assert_ne!(name, key.as_bytes());
            assert_eq!(slot(&name), slot(key.as_bytes()), "{key}");
        }
    }
}
