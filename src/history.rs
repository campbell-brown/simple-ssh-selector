//! Remembers which hosts were picked most recently, so they can be listed first.
//!
//! The history file holds one alias per line, most recent first.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::ssh_config::Host;

/// Far more hosts than anyone uses regularly, while keeping the file tiny.
const HISTORY_LIMIT: usize = 100;

pub fn default_path() -> Option<PathBuf> {
    // Linux has a state folder. macOS and Windows do not, so use the local data folder there.
    let base_dir = dirs::state_dir().or_else(dirs::data_local_dir)?;
    Some(base_dir.join("sss").join("history"))
}

/// Reads the recent aliases, most recent first. A missing file is an empty history.
pub fn load(path: &Path) -> io::Result<Vec<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text.lines().map(str::to_string).collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// Moves `alias` to the top of the history file.
pub fn record(path: &Path, alias: &str) -> io::Result<()> {
    let recent = with_most_recent(load(path)?, alias);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, recent.join("\n") + "\n")
}

/// Puts pinned hosts first in config file order, then recently picked hosts, most recent first.
/// The other hosts keep their config file order.
pub fn order_by_pins_then_recent(mut hosts: Vec<Host>, recent: &[String]) -> Vec<Host> {
    // The sort is stable, so pinned hosts, which all get the same key, keep their config file order.
    hosts.sort_by_key(|host| {
        if host.pinned {
            return (false, 0);
        }
        let recent_position = recent
            .iter()
            .position(|alias| *alias == host.alias)
            .unwrap_or(usize::MAX);
        (true, recent_position)
    });
    hosts
}

fn with_most_recent(mut recent: Vec<String>, alias: &str) -> Vec<String> {
    recent.retain(|existing| existing != alias);
    recent.insert(0, alias.to_string());
    recent.truncate(HISTORY_LIMIT);
    recent
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(alias: &str) -> Host {
        Host {
            alias: alias.to_string(),
            host_name: None,
            user: None,
            port: None,
            jumps: Vec::new(),
            name: None,
            tags: Vec::new(),
            pinned: false,
        }
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn recent_hosts_come_first_and_others_keep_order() {
        let hosts = vec![host("a"), host("b"), host("c"), host("d")];
        let ordered = order_by_pins_then_recent(hosts, &strings(&["c", "gone", "a"]));
        let aliases: Vec<&str> = ordered.iter().map(|host| host.alias.as_str()).collect();
        assert_eq!(aliases, ["c", "a", "b", "d"]);
    }

    #[test]
    fn pinned_hosts_come_first_in_config_order() {
        let mut hosts = vec![host("a"), host("b"), host("c"), host("d"), host("e")];
        hosts[3].pinned = true;
        hosts[1].pinned = true;
        let ordered = order_by_pins_then_recent(hosts, &strings(&["d", "e", "c"]));
        let aliases: Vec<&str> = ordered.iter().map(|host| host.alias.as_str()).collect();
        assert_eq!(aliases, ["b", "d", "e", "c", "a"]);
    }

    #[test]
    fn most_recent_moves_to_top_without_duplicates() {
        let recent = with_most_recent(strings(&["a", "b", "c"]), "b");
        assert_eq!(recent, ["b", "a", "c"]);
    }

    #[test]
    fn history_is_capped() {
        let full: Vec<String> = (0..HISTORY_LIMIT)
            .map(|number| number.to_string())
            .collect();
        let recent = with_most_recent(full, "new");
        assert_eq!(recent.len(), HISTORY_LIMIT);
        assert_eq!(recent[0], "new");
    }

    #[test]
    fn record_then_load_round_trips() {
        let path = std::env::temp_dir()
            .join(format!("sss-history-test-{}", std::process::id()))
            .join("history");
        record(&path, "a").unwrap();
        record(&path, "b").unwrap();
        let recent = load(&path).unwrap();
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
        assert_eq!(recent, ["b", "a"]);
    }

    #[test]
    fn missing_file_is_empty_history() {
        let path = std::env::temp_dir().join("sss-history-does-not-exist");
        assert_eq!(load(&path).unwrap(), Vec::<String>::new());
    }
}
