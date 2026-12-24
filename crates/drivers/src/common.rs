use std::collections::BTreeSet;

use ig_core::{
    ActionResult, ActionResults, AppError, Cell, ErrorCode, FileVersion, Filter, RowKey,
    TableAction,
};
use tokio::sync::watch;

pub struct Openings(watch::Sender<usize>);

pub struct Opening<'a>(&'a watch::Sender<usize>);

impl Clone for Openings {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl Default for Openings {
    fn default() -> Self {
        Self(watch::Sender::new(0))
    }
}

impl Openings {
    pub fn start(&self) -> Opening<'_> {
        self.0.send_modify(|count| *count += 1);
        Opening(&self.0)
    }

    pub async fn settled(&self) {
        let _ = self.0.subscribe().wait_for(|count| *count == 0).await;
    }
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        self.0.send_modify(|count| *count -= 1);
    }
}

pub fn shorten(text: Option<String>, limit: usize) -> Option<Cell> {
    text.map(|mut text| {
        let end = text.char_indices().nth(limit).map(|(index, _)| index);
        text.truncate(end.unwrap_or(text.len()));
        Cell {
            text,
            truncated: end.is_some(),
        }
    })
}

pub fn count_distinct(keys: &[RowKey]) -> u64 {
    keys.iter().collect::<BTreeSet<_>>().len() as u64
}

pub fn required(filter: &Filter) -> Result<&str, AppError> {
    let value = filter.value.as_deref();
    value.ok_or_else(|| ErrorCode::RequestInvalid.into())
}

pub fn file_version(bytes: Option<u64>, digest: Option<String>) -> FileVersion {
    FileVersion {
        bytes,
        version: digest.unwrap_or_else(|| "null".to_owned()),
    }
}

pub fn escape_pattern(text: &str, escape: char) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if character == escape || matches!(character, '%' | '_') {
            escaped.push(escape);
        }
        escaped.push(character);
    }
    escaped
}

pub fn split_list(text: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let mut item = String::new();
        let mut is_quoted = false;
        let mut was_quoted = false;
        let mut end = rest.len();
        let mut characters = rest.char_indices().peekable();
        while let Some((index, character)) = characters.next() {
            match character {
                '"' if is_quoted && characters.next_if(|(_, next)| *next == '"').is_some() => {
                    item.push('"');
                }
                '"' if is_quoted || item.trim().is_empty() => {
                    if !is_quoted {
                        item.clear();
                    }
                    is_quoted = !is_quoted;
                    was_quoted = true;
                }
                ',' if !is_quoted => {
                    end = index;
                    break;
                }
                _ if was_quoted && !is_quoted => {}
                _ => item.push(character),
            }
        }
        let item = if was_quoted {
            item
        } else {
            item.trim().to_owned()
        };
        if was_quoted || !item.is_empty() {
            items.push(item);
        }
        rest = rest.get(end + 1..).unwrap_or_default();
    }
    items
}

pub fn same_result(action: &TableAction, error: Option<&str>) -> ActionResults {
    let results = action.tables.iter().map(|table| ActionResult {
        table: table.clone(),
        error: error.map(str::to_owned),
    });
    ActionResults {
        results: results.collect(),
    }
}

pub fn refusal(error: AppError) -> Result<String, AppError> {
    match error {
        AppError {
            code: ErrorCode::QueryFailed,
            message: Some(message),
            ..
        } => Ok(message),
        error => Err(error),
    }
}

pub const REFERENCE_ACTIONS: [&str; 5] = [
    "NO ACTION",
    "RESTRICT",
    "CASCADE",
    "SET NULL",
    "SET DEFAULT",
];

#[cfg(any(test, feature = "postgres", feature = "sqlite"))]
pub fn renames(wanted: Vec<(&str, &str)>) -> Vec<(String, String)> {
    let mut pending: Vec<_> = wanted
        .iter()
        .filter(|(old, new)| old != new)
        .map(|&(old, new)| (old.to_owned(), new.to_owned()))
        .collect();
    let mut ordered = Vec::new();
    while !pending.is_empty() {
        let free = pending
            .iter()
            .position(|(_, new)| pending.iter().all(|(old, _)| old != new));
        if let Some(index) = free {
            ordered.push(pending.remove(index));
            continue;
        }
        let is_used = |name: &str| wanted.iter().any(|&(old, new)| old == name || new == name);
        let mut temporary = "renaming".to_owned();
        while is_used(&temporary) {
            temporary.push('_');
        }
        let old = std::mem::replace(&mut pending[0].0, temporary.clone());
        ordered.push((old, temporary));
    }
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;

    type Pairs<'a> = &'a [(&'a str, &'a str)];

    #[test]
    fn orders_renames_and_breaks_cycles() {
        let cases: [(Pairs, Pairs); 4] = [
            (&[("a", "a"), ("b", "c")], &[("b", "c")]),
            (&[("a", "b"), ("b", "c")], &[("b", "c"), ("a", "b")]),
            (
                &[("a", "b"), ("b", "a")],
                &[("a", "renaming"), ("b", "a"), ("renaming", "b")],
            ),
            (
                &[("a", "b"), ("b", "a"), ("renaming", "renaming")],
                &[("a", "renaming_"), ("b", "a"), ("renaming_", "b")],
            ),
        ];

        for (wanted, expected) in cases {
            let ordered = renames(wanted.to_vec());
            let ordered: Vec<_> = ordered.iter().map(|(a, b)| (&**a, &**b)).collect();
            assert_eq!(ordered, expected);
        }
    }

    #[test]
    fn shortens_by_character() {
        let cell = |text: &str, truncated| {
            Some(Cell {
                text: text.to_owned(),
                truncated,
            })
        };

        assert_eq!(shorten(None, 2), None);
        assert_eq!(shorten(Some(String::new()), 2), cell("", false));
        assert_eq!(shorten(Some("đủ".to_owned()), 2), cell("đủ", false));
        assert_eq!(shorten(Some("đủ rồi".to_owned()), 2), cell("đủ", true));
    }

    #[test]
    fn splits_a_list() {
        let cases: [(&str, &[&str]); 8] = [
            ("", &[]),
            (" , ,", &[]),
            ("a", &["a"]),
            (" a , b c,d ", &["a", "b c", "d"]),
            (r#""a, b", c"#, &["a, b", "c"]),
            (r#""", " x " ,"#, &["", " x "]),
            (r#""{""a"": 1}",{1"#, &[r#"{"a": 1}"#, "{1"]),
            (r#"5" pipe,6""#, &[r#"5" pipe"#, r#"6""#]),
        ];

        for (input, expected) in cases {
            assert_eq!(split_list(input), expected, "{input:?}");
        }
    }

    #[test]
    fn escapes_pattern_characters() {
        assert_eq!(escape_pattern(r"50%_\", '\\'), r"50\%\_\\");
        assert_eq!(escape_pattern(r"50%_\!", '!'), r"50!%!_\!!");
    }
}
