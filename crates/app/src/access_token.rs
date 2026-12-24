use std::{error::Error, ffi::OsString};

pub const VARIABLE: &str = "ADMINER_INSTRUMENT_TOKEN";
const SHORTEST_TOKEN: usize = 32;

pub fn given_or_random(given: Option<OsString>) -> Result<String, Box<dyn Error>> {
    match given {
        Some(value) => validate(&value.to_string_lossy()),
        None => random(),
    }
}

fn validate(token: &str) -> Result<String, Box<dyn Error>> {
    let is_safe = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    if token.len() < SHORTEST_TOKEN || !token.bytes().all(is_safe) {
        return Err(format!(
            "{VARIABLE} must have at least {SHORTEST_TOKEN} characters, only letters, digits, - and _"
        )
        .into());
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
        let long = "x".repeat(SHORTEST_TOKEN);
        assert!(validate(&long).is_ok());
        assert!(validate(&long[1..]).is_err());
        for part in ["", " ", ";", "\n", "é"] {
            let token = format!("{long}{part}{long}");
            assert_eq!(validate(&token).is_ok(), part.is_empty(), "{part:?}");
        }
    }

    #[test]
    fn never_repeats_a_refused_token() {
        let error = validate("short-secret").unwrap_err().to_string();
        assert!(!error.contains("short-secret"), "{error}");
    }
}
