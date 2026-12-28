use std::{
    env,
    ffi::OsString,
    io::{self, Write},
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
};

use crate::{access_token, password};

pub const PORT_VARIABLE: &str = "ADMINER_INSTRUMENT_KEPT_PORT";

pub struct NextStart {
    pub program: PathBuf,
    pub port: u16,
    pub token: String,
    pub password: Option<OsString>,
}

impl NextStart {
    pub fn run(self) -> ExitCode {
        let mut command = self.command(env::args_os().skip(1));
        if writeln!(io::stdout(), "Adminer Instrument starts again.").is_err() {
            command.stdout(Stdio::null()).stderr(Stdio::null());
        }
        match replace_this_process(command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                let program = self.program.display();
                let _ = writeln!(io::stderr(), "error: cannot start {program}: {error}");
                ExitCode::FAILURE
            }
        }
    }

    fn command(&self, arguments: impl IntoIterator<Item = OsString>) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(arguments)
            .env(PORT_VARIABLE, self.port.to_string())
            .env(access_token::VARIABLE, &self.token);
        if let Some(password) = &self.password {
            command.env(password::VARIABLE, password);
        }
        command
    }
}

pub fn kept_port(value: Option<OsString>) -> Option<u16> {
    value?.to_str()?.parse().ok()
}

#[cfg(unix)]
fn replace_this_process(mut command: Command) -> io::Result<()> {
    Err(std::os::unix::process::CommandExt::exec(&mut command))
}

#[cfg(windows)]
fn replace_this_process(mut command: Command) -> io::Result<()> {
    if !crate::detached::windows::has_console() {
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0000_0208);
    }
    command.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(password: Option<&str>) -> NextStart {
        NextStart {
            program: "/opt/adminer-instrument".into(),
            port: 7511,
            token: "the-token".to_owned(),
            password: password.map(OsString::from),
        }
    }

    #[test]
    fn hands_over_secrets_in_the_environment_only() {
        let options = ["--listen", "0.0.0.0", "--no-open"].map(OsString::from);

        let command = next(Some("the-password")).command(options.clone());

        assert_eq!(command.get_program(), "/opt/adminer-instrument");
        assert!(command.get_args().eq(options.iter()));
        let variables: Vec<_> = command
            .get_envs()
            .map(|(name, value)| (name.to_str().unwrap(), value.unwrap().to_str().unwrap()))
            .collect();
        assert_eq!(
            variables,
            [
                (PORT_VARIABLE, "7511"),
                (password::VARIABLE, "the-password"),
                (access_token::VARIABLE, "the-token"),
            ]
        );
    }

    #[test]
    fn a_password_that_was_not_given_stays_away() {
        let command = next(None).command([]);

        assert!(
            command
                .get_envs()
                .all(|(name, _)| name != password::VARIABLE)
        );
    }

    #[test]
    fn a_damaged_port_is_ignored() {
        assert_eq!(kept_port(Some("7511".into())), Some(7511));
        for value in [None, Some(""), Some("65536"), Some("port")] {
            assert_eq!(kept_port(value.map(OsString::from)), None, "{value:?}");
        }
    }
}
