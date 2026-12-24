pub fn list_matches(patterns: &[String], name: &str) -> bool {
    let mut found = false;
    for pattern in patterns {
        match pattern.strip_prefix('!') {
            Some(negated) if matches(negated.as_bytes(), name.as_bytes()) => return false,
            Some(_) => {}
            None => found |= matches(pattern.as_bytes(), name.as_bytes()),
        }
    }
    found
}

fn matches(pattern: &[u8], name: &[u8]) -> bool {
    match (pattern, name) {
        ([], []) => true,
        ([b'*', rest @ ..], _) => {
            matches(rest, name) || (!name.is_empty() && matches(pattern, &name[1..]))
        }
        ([b'?', pattern @ ..], [_, name @ ..]) => matches(pattern, name),
        ([wanted, pattern @ ..], [found, name @ ..]) => wanted == found && matches(pattern, name),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_negated_pattern_wins_over_a_match() {
        let patterns = ["*.example.com", "!old.example.com", "db-?"].map(String::from);

        assert!(list_matches(&patterns, "new.example.com"));
        assert!(list_matches(&patterns, "db-1"));
        assert!(!list_matches(&patterns, "old.example.com"));
        assert!(!list_matches(&patterns, "db-10"));
        assert!(!list_matches(&patterns[1..2], "new.example.com"));
    }
}
