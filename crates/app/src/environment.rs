use std::{env, ffi::OsString};

pub fn take(variable: &str) -> Option<OsString> {
    let value = env::var_os(variable)?;
    // SAFETY: called at the start of main, before any other thread exists.
    unsafe { env::remove_var(variable) };
    Some(value)
}
