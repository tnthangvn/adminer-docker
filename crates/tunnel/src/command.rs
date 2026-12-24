use std::process::Stdio;

use tokio::io::{Join, join};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::Error;
use crate::held::Held;

pub type CommandStream = Held<Join<ChildStdout, ChildStdin>, Running>;

pub struct Running(Child);

pub fn run(command: &str) -> Result<CommandStream, Error> {
    let mut child = shell(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| Error::Unreachable)?;
    let input = child.stdin.take().ok_or(Error::Unreachable)?;
    let output = child.stdout.take().ok_or(Error::Unreachable)?;
    Ok(Held::new(join(output, input), Running(child)))
}

#[cfg(unix)]
fn shell(command: &str) -> Command {
    let shell = std::env::var_os("SHELL").filter(|shell| !shell.is_empty());
    let mut process = Command::new(shell.unwrap_or_else(|| "/bin/sh".into()));
    process
        .arg("-c")
        .arg(format!("exec {command}"))
        .process_group(0);
    process
}

#[cfg(windows)]
fn shell(command: &str) -> Command {
    let mut process = Command::new("cmd.exe");
    process
        .args(["/D", "/S", "/C"])
        .raw_arg(format!("\"{command}\""));
    process
}

impl Drop for Running {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(group) = self
            .0
            .id()
            .and_then(|id| rustix::process::Pid::from_raw(id.cast_signed()))
        {
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
        }
        #[cfg(not(unix))]
        let _ = self.0.start_kill();
    }
}
