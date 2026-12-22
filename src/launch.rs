//! Hands the terminal over to `ssh` for the chosen host.

use std::io;
use std::path::Path;
use std::process::{Command, ExitCode};

/// Runs `ssh` for `alias`, reading `config` instead of `~/.ssh/config` if it is given.
/// On Windows it returns ssh's exit code. On Unix it returns only if ssh could not start.
/// ssh reads the alias's settings from the config itself, so only the alias, and the config file if one is given, is passed.
pub fn ssh(alias: &str, config: Option<&Path>) -> io::Result<ExitCode> {
    let mut command = Command::new("ssh");
    if let Some(config) = config {
        command.arg("-F").arg(config);
    }
    // `--` stops an alias that starts with `-` from being read as an option.
    command.arg("--").arg(alias);
    run(command)
}

/// On Unix, sss replaces itself with ssh, so no sss process waits in the background.
#[cfg(unix)]
fn run(mut command: Command) -> io::Result<ExitCode> {
    use std::os::unix::process::CommandExt;
    // `exec` only returns if ssh could not start.
    Err(command.exec())
}

/// Windows cannot replace a process, so sss waits for ssh and passes its exit code on.
#[cfg(not(unix))]
fn run(mut command: Command) -> io::Result<ExitCode> {
    let status = command.status()?;
    let code = status.code().unwrap_or(1);
    Ok(ExitCode::from(u8::try_from(code).unwrap_or(1)))
}
