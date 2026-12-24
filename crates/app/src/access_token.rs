use std::{env, error::Error};

const VARIABLE: &str = "ADMINER_INSTRUMENT_TOKEN";

pub fn from_env_or_random() -> Result<String, Box<dyn Error>> {
    match env::var_os(VARIABLE) {
        Some(value) => validate(&value.to_string_lossy()),
        None => random(),
    }
}

fn validate(token: &str) -> Result<String, Box<dyn Error>> {
    let is_safe = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    if token.is_empty() || !token.bytes().all(is_safe) {
        return Err(format!("{VARIABLE} must contain only letters, digits, - and _").into());
    }
    Ok(token.to_owned())
}

pub fn random() -> Result<String, Box<dyn Error>> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_tokens_are_valid_and_differ() {
        let first = random().unwrap();

        assert_eq!(first.len(), 64);
        assert!(validate(&first).is_ok());
        assert_ne!(first, random().unwrap());
    }

    #[test]
    fn rejects_tokens_that_would_weaken_or_break_the_link() {
        for token in ["", " ", "a;b", "a b", "a\nb", "é"] {
            assert!(validate(token).is_err(), "{token:?}");
        }
    }
}
