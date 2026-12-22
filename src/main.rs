//! sss: pick a host from ~/.ssh/config and run `ssh` for it.

mod fuzzy;
mod history;
mod launch;
mod picker;
mod ssh_config;

use clap::Parser;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// clap also adds `--help` and `--version`, and rejects any other argument.
// `about` and `version` are read from Cargo.toml.
// `bin_name` keeps the usage line as `sss` on Windows, where the program file is `sss.exe`.
#[derive(Parser)]
#[command(about, version, bin_name = "sss")]
struct Arguments {
    /// Words to start the filter with. A single word that is exactly a host's alias runs ssh for it straight away
    #[arg(value_name = "FILTER")]
    filter: Vec<String>,

    /// Read this ssh config file instead of ~/.ssh/config, and pass it on to ssh
    // `-F` is the letter ssh uses for the same thing.
    #[arg(short = 'F', long = "config", value_name = "FILE")]
    config: Option<PathBuf>,

    /// Use the whole terminal instead of a few lines below the prompt
    #[arg(long)]
    fullscreen: bool,

    /// Passed to ssh after the host, as if typed after `ssh <host>`, such as `-L 5432:localhost:5432` or a command
    // `last` means these come only after `--`, so they are never mistaken for filter words.
    #[arg(last = true, value_name = "SSH ARGUMENTS")]
    for_ssh: Vec<String>,
}

fn main() -> ExitCode {
    let arguments = Arguments::parse();
    match run(&arguments) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("sss: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: &Arguments) -> Result<ExitCode, Box<dyn Error>> {
    let ssh_dir = ssh_config::ssh_dir().ok_or("cannot find the home folder")?;
    let config_path = arguments
        .config
        .clone()
        .unwrap_or_else(|| ssh_dir.join("config"));
    let config = ssh_config::load(&config_path, &ssh_dir)
        .map_err(|error| format!("cannot read {}: {error}", config_path.display()))?;
    // A mistake in an sss setting is reported but does not stop the picker, because the hosts still work.
    for warning in &config.warnings {
        eprintln!("sss: {warning}");
    }
    let history_path = history::default_path();
    let alias = if let Some(host) = exact_alias_match(&config, &arguments.filter) {
        host.alias.clone()
    } else {
        if config.hosts.is_empty() {
            return Err(format!("no hosts found in {}", config_path.display()).into());
        }
        let recent = history_path.as_deref().map_or_default(load_history);
        let hosts = history::order_by_pins_then_recent(config.hosts, &recent);
        let query = arguments.filter.join(" ");
        let Some(chosen) = picker::pick(
            &hosts,
            &query,
            config.hidden_hosts.len(),
            arguments.fullscreen,
        )?
        else {
            return Ok(ExitCode::SUCCESS);
        };
        chosen.alias.clone()
    };
    // Checked before the history is saved, so a refused alias is not listed first next time.
    launch::check_alias(&alias).map_err(|error| format!("cannot start ssh: {error}"))?;
    if let Some(path) = &history_path {
        // A history that cannot be saved should not stop ssh from starting.
        if let Err(error) = history::record(path, &alias) {
            eprintln!("sss: cannot save history to {}: {error}", path.display());
        }
    }
    launch::ssh(&alias, arguments.config.as_deref(), &arguments.for_ssh)
        .map_err(|error| format!("cannot start ssh: {error}").into())
}

/// The host whose alias is exactly the one filter word, ignoring case as ssh does.
/// Hidden hosts count, because hiding a host only keeps it out of the list.
fn exact_alias_match<'a>(
    config: &'a ssh_config::Config,
    filter: &[String],
) -> Option<&'a ssh_config::Host> {
    let [word] = filter else {
        return None;
    };
    config
        .hosts
        .iter()
        .chain(&config.hidden_hosts)
        .find(|host| host.alias.eq_ignore_ascii_case(word))
}

/// The history only orders the list, so a history that cannot be read should not stop sss.
fn load_history(path: &Path) -> Vec<String> {
    history::load(path).unwrap_or_else(|error| {
        eprintln!("sss: cannot read history from {}: {error}", path.display());
        Vec::new()
    })
}
