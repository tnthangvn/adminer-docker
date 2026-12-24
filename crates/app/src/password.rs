use std::{error::Error, ffi::OsString, fs, path::Path};

use ig_server::AccessPassword;

pub const VARIABLE: &str = "ADMINER_INSTRUMENT_PASSWORD";

pub fn read(
    variable: Option<OsString>,
    file: Option<&Path>,
) -> Result<AccessPassword, Box<dyn Error>> {
    let password = match (variable, file) {
        (Some(_), Some(_)) => {
            return Err(format!(
                "the password is set twice, use only {VARIABLE} or --password-file"
            )
            .into());
        }
        (Some(value), None) => value
            .into_string()
            .map_err(|_| format!("{VARIABLE} is not valid UTF-8"))?,
        (None, Some(path)) => {
            let content = fs::read_to_string(path).map_err(|error| {
                format!("cannot read the password file {}: {error}", path.display())
            })?;
            content.trim_end_matches(['\r', '\n']).to_owned()
        }
        (None, None) => {
            return Err(format!(
                "opening the app to the network needs an access password of at least 12 characters. \
                 Set it in {VARIABLE}, or put it in a file and pass --password-file <PATH>"
            )
            .into());
        }
    };
    Ok(AccessPassword::new(&password)?)
}

#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    fn failure(variable: Option<&str>, file: Option<&Path>) -> String {
        read(variable.map(OsString::from), file)
            .err()
            .unwrap()
            .to_string()
    }

    #[test]
    fn needs_one_password_that_is_long_enough() {
        let missing = failure(None, None);
        assert!(missing.contains(VARIABLE) && missing.contains("--password-file"));
        assert!(failure(Some("short-one"), None).contains("at least 12"));
        assert!(read(Some(crate::access_token::random().unwrap().into()), None).is_ok());
    }

    #[test]
    fn never_repeats_the_password() {
        let file = Path::new("/nowhere/password");
        for message in [
            failure(Some("short-one"), None),
            failure(Some("short-one"), Some(file)),
            failure(None, Some(file)),
        ] {
            assert!(!message.contains("short-one"), "{message}");
        }
    }

    #[test]
    fn reads_the_file_without_its_last_line_break() {
        let path = env::temp_dir().join(crate::access_token::random().unwrap());
        for (content, is_long_enough) in [
            ("123456789012\n", true),
            ("123456789012\r\n", true),
            ("12345678901\n\n", false),
        ] {
            fs::write(&path, content).unwrap();
            assert_eq!(read(None, Some(&path)).is_ok(), is_long_enough);
        }
        fs::remove_file(path).unwrap();
    }
}
