//! sss: pick a host from ~/.ssh/config and run `ssh` for it.

mod fuzzy;
mod history;
mod launch;
mod picker;
mod ssh_config;

use clap::Parser;
use std::error::Error;
use std::path::Path;
use std::process::ExitCode;

// sss has no options of its own. clap adds `--help` and `--version`, and rejects any other argument.
// `about` and `version` are read from Cargo.toml.
// `bin_name` keeps the usage line as `sss` on Windows, where the program file is `sss.exe`.
#[derive(Parser)]
#[command(about, version, bin_name = "sss")]
struct Arguments {}

fn main() -> ExitCode {
    Arguments::parse();
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("sss: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, Box<dyn Error>> {
    let config_path = ssh_config::default_path().ok_or("cannot find the home folder")?;
    let config = ssh_config::load(&config_path)
        .map_err(|error| format!("cannot read {}: {error}", config_path.display()))?;
    // A mistake in an sss setting is reported but does not stop the picker, because the hosts still work.
    for warning in &config.warnings {
        eprintln!("sss: {warning}");
    }
    if config.hosts.is_empty() {
        return Err(format!("no hosts found in {}", config_path.display()).into());
    }
    let history_path = history::default_path();
    let recent = history_path.as_deref().map_or_default(load_history);
    let hosts = history::order_by_recent(config.hosts, &recent);

    let Some(chosen) = picker::pick(&hosts)? else {
        return Ok(ExitCode::SUCCESS);
    };
    if let Some(path) = &history_path {
        // A history that cannot be saved should not stop ssh from starting.
        if let Err(error) = history::record(path, &chosen.alias) {
            eprintln!("sss: cannot save history to {}: {error}", path.display());
        }
    }
    launch::ssh(&chosen.alias).map_err(|error| format!("cannot start ssh: {error}").into())
}

/// The history only orders the list, so a history that cannot be read should not stop sss.
fn load_history(path: &Path) -> Vec<String> {
    history::load(path).unwrap_or_else(|error| {
        eprintln!("sss: cannot read history from {}: {error}", path.display());
        Vec::new()
    })
}
