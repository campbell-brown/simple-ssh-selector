//! Hands the terminal over to `ssh` for the chosen host.

use std::io;
use std::path::Path;
use std::process::{Command, ExitCode};

/// Runs `ssh` for `alias`, reading `config` instead of `~/.ssh/config` if it is given.
/// `extra_arguments` go after the alias, as if typed after `ssh <alias>`, such as `-L 5432:localhost:5432` or a command.
/// On Windows it returns ssh's exit code. On Unix it returns only if ssh could not start.
/// ssh reads the alias's settings from the config itself, so they are not passed.
/// Call `check_alias` first.
pub fn ssh(alias: &str, config: Option<&Path>, extra_arguments: &[String]) -> io::Result<ExitCode> {
    let mut command = Command::new("ssh");
    if let Some(config) = config {
        command.arg("-F").arg(config);
    }
    command.arg(alias).args(extra_arguments);
    run(command)
}

/// Refuses an alias that ssh would read as an option, because it starts with `-`.
/// OpenSSH 9.6 and later refuse these host names too.
/// `ssh -- <alias>` would avoid the problem, but then ssh reads options after the alias as part of the command.
pub fn check_alias(alias: &str) -> io::Result<()> {
    if alias.starts_with('-') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("the alias \"{alias}\" starts with \"-\", so ssh would read it as an option"),
        ));
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_an_alias_that_starts_with_a_dash() {
        let error = check_alias("-oProxyCommand=x").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
}
