//! Reads the hosts from an OpenSSH client config file.
//!
//! This is not a full OpenSSH parser.
//! It reads only what the picker shows: each concrete `Host` alias, and its `HostName`, `User`, `Port`, `ProxyJump` and `ProxyCommand`.
//! It follows OpenSSH's rules for which settings apply to a host, which are in its `readconf.c`, except that `Match` blocks are ignored.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// OpenSSH stops following nested `Include` directives at this depth (`READCONF_MAX_DEPTH` in its `readconf.c`).
const INCLUDE_DEPTH_LIMIT: usize = 16;
const DEFAULT_SSH_PORT: &str = "22";

#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_field_names,
    reason = "`host_name` mirrors OpenSSH's `HostName` setting"
)]
pub struct Host {
    pub alias: String,
    pub host_name: Option<String>,
    pub user: Option<String>,
    pub port: Option<String>,
    /// Jump hosts in connection order, first hop first.
    pub jumps: Vec<String>,
}

impl Host {
    /// The `user@host:port` this alias connects to. The default port is left out.
    pub fn destination(&self) -> String {
        let host_name = match &self.host_name {
            Some(host_name) => host_name.replace("%h", &self.alias),
            None => self.alias.clone(),
        };
        let user = self
            .user
            .as_ref()
            .map(|user| format!("{user}@"))
            .unwrap_or_default();
        let port = self
            .port
            .as_ref()
            .filter(|port| port.as_str() != DEFAULT_SSH_PORT)
            .map(|port| format!(":{port}"))
            .unwrap_or_default();
        format!("{user}{host_name}{port}")
    }
}

pub fn default_path() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".ssh").join("config"))
}

/// Reads the hosts from the config file at `path`, following its `Include` directives.
pub fn load(path: &Path) -> io::Result<Vec<Host>> {
    let text = fs::read_to_string(path)?;
    // OpenSSH reads relative Include paths in a user config from ~/.ssh, which is the config file's folder.
    let context = FileContext {
        ssh_dir: path.parent().unwrap_or(Path::new(".")),
        depth: 0,
        enclosing: Vec::new(),
    };
    Ok(parse_hosts(&parse_blocks(&text, &context)))
}

/// One `Keyword value` line. The keyword is lowercase because OpenSSH keywords are case-insensitive.
#[derive(Debug, Clone)]
struct Directive {
    keyword: String,
    value: String,
}

fn parse_directives(text: &str) -> Vec<Directive> {
    text.lines().filter_map(parse_directive).collect()
}

fn parse_directive(line: &str) -> Option<Directive> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let keyword_end = line
        .find(|character: char| character.is_whitespace() || character == '=')
        .unwrap_or(line.len());
    let (keyword, rest) = line.split_at(keyword_end);
    // OpenSSH allows `Keyword value`, `Keyword=value` and `Keyword = value`.
    let rest = rest.trim_start();
    let value = rest.strip_prefix('=').unwrap_or(rest).trim();
    Some(Directive {
        keyword: keyword.to_lowercase(),
        value: value.to_string(),
    })
}

#[derive(Debug, Clone)]
enum Condition {
    Host(Vec<String>),
    /// `Match` criteria can depend on the network or run commands, so they are not evaluated.
    /// Their settings are ignored.
    Match,
}

impl Condition {
    fn matches(&self, name: &str) -> bool {
        match self {
            Condition::Host(patterns) => host_patterns_match(patterns, name),
            Condition::Match => false,
        }
    }
}

/// Settings that apply to a host when every one of the block's conditions matches it.
struct Block {
    /// The block's own `Host` or `Match` condition, after the conditions of the blocks that include its file.
    conditions: Vec<Condition>,
    settings: Vec<Directive>,
}

impl Block {
    fn new(conditions: Vec<Condition>) -> Self {
        Self {
            conditions,
            settings: Vec::new(),
        }
    }

    fn applies_to(&self, name: &str) -> bool {
        self.conditions
            .iter()
            .all(|condition| condition.matches(name))
    }
}

/// Where a config file sits: its folder for relative includes, how deeply it is included, and by which block.
struct FileContext<'a> {
    ssh_dir: &'a Path,
    depth: usize,
    /// The conditions of the block that holds the `Include` line for this file.
    enclosing: Vec<Condition>,
}

impl FileContext<'_> {
    fn with_condition(&self, condition: Condition) -> Vec<Condition> {
        let mut conditions = self.enclosing.clone();
        conditions.push(condition);
        conditions
    }
}

fn parse_blocks(text: &str, context: &FileContext) -> Vec<Block> {
    // Settings before the first Host or Match line belong to the block that included this file.
    // In the top-level file there is no such block, so they apply to every host.
    let mut blocks = vec![Block::new(context.enclosing.clone())];
    for directive in parse_directives(text) {
        let conditions = match directive.keyword.as_str() {
            "host" => context.with_condition(Condition::Host(split_arguments(&directive.value))),
            "match" => context.with_condition(Condition::Match),
            "include" => {
                let current_conditions = blocks
                    .last()
                    .map(|block| block.conditions.clone())
                    .unwrap_or_default();
                blocks.extend(include_blocks(
                    &directive.value,
                    context,
                    &current_conditions,
                ));
                // OpenSSH goes back to the including block after an Include, so later settings still belong to it.
                current_conditions
            }
            _ => {
                if let Some(block) = blocks.last_mut() {
                    block.settings.push(directive);
                }
                continue;
            }
        };
        blocks.push(Block::new(conditions));
    }
    blocks
}

/// The blocks of every file an `Include` line names.
/// Everything in them also needs `current_conditions` to match, as OpenSSH does for an Include inside a Host block.
fn include_blocks(
    value: &str,
    context: &FileContext,
    current_conditions: &[Condition],
) -> Vec<Block> {
    if context.depth >= INCLUDE_DEPTH_LIMIT {
        return Vec::new();
    }
    let included_context = FileContext {
        ssh_dir: context.ssh_dir,
        depth: context.depth + 1,
        enclosing: current_conditions.to_vec(),
    };
    include_paths(value, context.ssh_dir)
        .iter()
        // OpenSSH skips an Include that matches no files, and reports an error for a file it cannot read.
        // sss skips both, so one bad file does not hide every host.
        .filter_map(|path| fs::read_to_string(path).ok())
        .flat_map(|text| parse_blocks(&text, &included_context))
        .collect()
}

fn include_paths(value: &str, ssh_dir: &Path) -> Vec<PathBuf> {
    split_arguments(value)
        .iter()
        .flat_map(|pattern| expand_file_glob(&resolve_include_path(pattern, ssh_dir)))
        .collect()
}

fn resolve_include_path(pattern: &str, ssh_dir: &Path) -> PathBuf {
    let home_relative = pattern
        .strip_prefix("~/")
        .or_else(|| pattern.strip_prefix("~\\"));
    if let (Some(rest), Some(home)) = (home_relative, dirs::home_dir()) {
        return home.join(rest);
    }
    // Joining an absolute path replaces the base, so absolute patterns pass through unchanged.
    ssh_dir.join(pattern)
}

/// Expands wildcards in the file name part of `path`. Wildcards in folder names are not supported.
fn expand_file_glob(path: &Path) -> Vec<PathBuf> {
    let file_pattern = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if !has_wildcard(file_pattern) {
        return vec![path.to_path_buf()];
    }
    let Some(Ok(entries)) = path.parent().map(fs::read_dir) else {
        return Vec::new();
    };
    let mut matched_paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|entry_path| is_file_name_match(entry_path, file_pattern))
        .collect();
    // OpenSSH reads glob matches in sorted order.
    matched_paths.sort();
    matched_paths
}

fn is_file_name_match(path: &Path, file_pattern: &str) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| glob_matches(file_pattern, name))
}

fn parse_hosts(blocks: &[Block]) -> Vec<Host> {
    concrete_aliases(blocks)
        .into_iter()
        .map(|alias| {
            let settings = resolve_settings(blocks, &alias);
            Host {
                jumps: jump_chain(blocks, &alias),
                host_name: settings.host_name,
                user: settings.user,
                port: settings.port,
                alias,
            }
        })
        .collect()
}

/// Every alias that names one host, in file order, without duplicates.
/// An alias is left out when its block can never apply to it, such as a Host line in a file included under a different Host.
fn concrete_aliases(blocks: &[Block]) -> Vec<String> {
    let mut aliases: Vec<String> = Vec::new();
    for block in blocks {
        let Some(Condition::Host(patterns)) = block.conditions.last() else {
            continue;
        };
        let new_aliases: Vec<&String> = patterns
            .iter()
            .filter(|pattern| is_concrete_pattern(pattern) && block.applies_to(pattern))
            .filter(|pattern| {
                !aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(pattern))
            })
            .collect();
        aliases.extend(new_aliases.into_iter().cloned());
    }
    aliases
}

fn is_concrete_pattern(pattern: &str) -> bool {
    !pattern.starts_with('!') && !has_wildcard(pattern)
}

/// A name matches when any pattern matches it and no negated (`!`) pattern matches it.
/// OpenSSH compares host names case-insensitively.
fn host_patterns_match(patterns: &[String], name: &str) -> bool {
    let name = name.to_lowercase();
    let mut is_matched = false;
    for pattern in patterns.iter().map(|pattern| pattern.to_lowercase()) {
        match pattern.strip_prefix('!') {
            Some(negated) if glob_matches(negated, &name) => return false,
            Some(_) => {}
            None => is_matched |= glob_matches(&pattern, &name),
        }
    }
    is_matched
}

#[derive(Default)]
struct Settings {
    host_name: Option<String>,
    user: Option<String>,
    port: Option<String>,
    proxy: Option<Proxy>,
}

/// `ProxyJump` and `ProxyCommand` share one setting in OpenSSH: whichever is set first wins.
enum Proxy {
    Jump(String),
    /// A command such as `aws ssm start-session` decides how to connect, so there are no jump hosts to show.
    Command,
}

impl Settings {
    fn apply_if_unset(&mut self, directive: &Directive) {
        let first_argument = split_arguments(&directive.value).into_iter().next();
        let slot = match directive.keyword.as_str() {
            "hostname" => &mut self.host_name,
            "user" => &mut self.user,
            "port" => &mut self.port,
            "proxyjump" => return set_if_unset(&mut self.proxy, first_argument.map(Proxy::Jump)),
            "proxycommand" => return set_if_unset(&mut self.proxy, Some(Proxy::Command)),
            _ => return,
        };
        set_if_unset(slot, first_argument);
    }
}

fn set_if_unset<T>(slot: &mut Option<T>, value: Option<T>) {
    if slot.is_none() {
        *slot = value;
    }
}

/// OpenSSH uses the first value it finds for each setting, so earlier blocks win.
fn resolve_settings(blocks: &[Block], name: &str) -> Settings {
    let mut settings = Settings::default();
    let matching_blocks = blocks.iter().filter(|block| block.applies_to(name));
    for directive in matching_blocks.flat_map(|block| &block.settings) {
        settings.apply_if_unset(directive);
    }
    settings
}

/// The jump hosts for `name`, first hop first.
/// When a jump host has its own `ProxyJump`, its hops come before it.
fn jump_chain(blocks: &[Block], name: &str) -> Vec<String> {
    let mut chain: Vec<String> = Vec::new();
    let mut visited_hosts = vec![name.to_lowercase()];
    let mut current_host = name.to_string();
    loop {
        let hops = jump_hops(&resolve_settings(blocks, &current_host));
        let Some(first_hop) = hops.first() else {
            break;
        };
        let first_hop_host = hop_host_name(first_hop).to_lowercase();
        // A loop such as `Host * ProxyJump bastion` makes the bastion jump through itself.
        let is_loop = visited_hosts.contains(&first_hop_host);
        chain.splice(
            0..0,
            hops.iter()
                .filter(|hop| !is_loop || *hop != first_hop)
                .cloned(),
        );
        if is_loop {
            break;
        }
        visited_hosts.push(first_hop_host.clone());
        current_host = first_hop_host;
    }
    chain
}

fn jump_hops(settings: &Settings) -> Vec<String> {
    match &settings.proxy {
        None | Some(Proxy::Command) => Vec::new(),
        Some(Proxy::Jump(value)) if value.eq_ignore_ascii_case("none") => Vec::new(),
        Some(Proxy::Jump(value)) => value
            .split(',')
            .map(str::trim)
            .filter(|hop| !hop.is_empty())
            .map(str::to_string)
            .collect(),
    }
}

/// The host part of a `[user@]host[:port]` hop.
fn hop_host_name(hop: &str) -> &str {
    let without_user = hop.rsplit_once('@').map_or(hop, |(_, host)| host);
    without_user
        .split_once(':')
        .map_or(without_user, |(host, _)| host)
}

/// Splits a value on whitespace, keeping quoted parts together.
/// An unquoted word that starts with `#` begins a comment, which ends the value.
fn split_arguments(value: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut open_quote: Option<char> = None;
    for character in value.chars() {
        match (character, open_quote) {
            ('"' | '\'', None) => open_quote = Some(character),
            (_, Some(quote)) if character == quote => open_quote = None,
            ('#', None) if current.is_empty() => break,
            (_, None) if character.is_whitespace() => {
                if !current.is_empty() {
                    arguments.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(character),
        }
    }
    if !current.is_empty() {
        arguments.push(current);
    }
    arguments
}

fn has_wildcard(pattern: &str) -> bool {
    pattern.contains(['*', '?'])
}

/// Matches `text` against a pattern where `*` matches any run of characters and `?` matches one character.
fn glob_matches(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let mut pattern_position = 0;
    let mut text_position = 0;
    // The last `*` seen, and the text position it currently matches up to.
    // On a mismatch, the star takes one more character and matching resumes after it.
    let mut last_star: Option<(usize, usize)> = None;
    while text_position < text.len() {
        match pattern.get(pattern_position) {
            Some('*') => {
                last_star = Some((pattern_position, text_position));
                pattern_position += 1;
            }
            Some(&expected) if expected == '?' || expected == text[text_position] => {
                pattern_position += 1;
                text_position += 1;
            }
            _ => {
                let Some((star_position, star_text_position)) = last_star else {
                    return false;
                };
                last_star = Some((star_position, star_text_position + 1));
                pattern_position = star_position + 1;
                text_position = star_text_position + 1;
            }
        }
    }
    pattern[pattern_position..]
        .iter()
        .all(|&character| character == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hosts_from(text: &str) -> Vec<Host> {
        let context = FileContext {
            ssh_dir: Path::new("."),
            depth: 0,
            enclosing: Vec::new(),
        };
        parse_hosts(&parse_blocks(text, &context))
    }

    fn aliases_from(text: &str) -> Vec<String> {
        hosts_from(text)
            .into_iter()
            .map(|host| host.alias)
            .collect()
    }

    #[test]
    fn reads_host_settings() {
        let hosts = hosts_from("Host web\n  HostName 10.0.0.5\n  User deploy\n  Port 2222\n");
        assert_eq!(
            hosts,
            vec![Host {
                alias: "web".to_string(),
                host_name: Some("10.0.0.5".to_string()),
                user: Some("deploy".to_string()),
                port: Some("2222".to_string()),
                jumps: Vec::new(),
            }]
        );
    }

    #[test]
    fn keywords_are_case_insensitive_and_accept_equals() {
        let hosts = hosts_from("host web\n  HOSTNAME=10.0.0.5\n  user = deploy\n");
        assert_eq!(hosts[0].host_name.as_deref(), Some("10.0.0.5"));
        assert_eq!(hosts[0].user.as_deref(), Some("deploy"));
    }

    #[test]
    fn skips_comments_and_blank_lines() {
        assert_eq!(
            aliases_from("# comment\n\nHost web\n  # HostName nope\n"),
            ["web"]
        );
    }

    #[test]
    fn lists_each_concrete_alias_once_in_file_order() {
        let text = "Host b a\nHost *.internal !c\nHost a\nHost c\n";
        assert_eq!(aliases_from(text), ["b", "a", "c"]);
    }

    #[test]
    fn first_value_wins_across_blocks() {
        let text = "Host web\n  User first\nHost *\n  User fallback\n  Port 2200\n";
        let host = &hosts_from(text)[0];
        assert_eq!(host.user.as_deref(), Some("first"));
        assert_eq!(host.port.as_deref(), Some("2200"));
    }

    #[test]
    fn settings_before_first_host_apply_to_all() {
        let host = &hosts_from("User everyone\nHost web\n  User ignored\n")[0];
        assert_eq!(host.user.as_deref(), Some("everyone"));
    }

    #[test]
    fn negated_pattern_excludes_host() {
        let text = "Host web db\nHost * !db\n  User deploy\n";
        let hosts = hosts_from(text);
        assert_eq!(hosts[0].user.as_deref(), Some("deploy"));
        assert_eq!(hosts[1].user, None);
    }

    #[test]
    fn match_block_settings_are_ignored() {
        let host = &hosts_from("Host web\nMatch exec \"true\"\n  User nope\n")[0];
        assert_eq!(host.user, None);
    }

    #[test]
    fn reads_proxy_jump_chain() {
        let host = &hosts_from("Host db\n  ProxyJump gw,bastion\n")[0];
        assert_eq!(host.jumps, ["gw", "bastion"]);
    }

    #[test]
    fn proxy_jump_none_means_no_jump() {
        let text = "Host bastion\n  ProxyJump none\nHost *\n  ProxyJump bastion\n";
        assert!(hosts_from(text)[0].jumps.is_empty());
    }

    #[test]
    fn follows_jump_hosts_of_jump_hosts() {
        let text = "Host db\n  ProxyJump deploy@bastion:2222\nHost bastion\n  ProxyJump gw\n";
        assert_eq!(hosts_from(text)[0].jumps, ["gw", "deploy@bastion:2222"]);
    }

    #[test]
    fn stops_at_jump_loops() {
        let text = "Host a\n  ProxyJump b\nHost b\n  ProxyJump a\nHost c\nHost *\n  ProxyJump c\n";
        let hosts = hosts_from(text);
        assert_eq!(hosts[0].jumps, ["b"]);
        assert_eq!(hosts[2].jumps, Vec::<String>::new());
    }

    #[test]
    fn destination_includes_user_and_non_default_port() {
        let host = Host {
            alias: "web".to_string(),
            host_name: Some("%h.example.com".to_string()),
            user: Some("deploy".to_string()),
            port: Some("2222".to_string()),
            jumps: Vec::new(),
        };
        assert_eq!(host.destination(), "deploy@web.example.com:2222");
    }

    #[test]
    fn destination_falls_back_to_alias_and_hides_default_port() {
        let host = Host {
            alias: "web".to_string(),
            host_name: None,
            user: None,
            port: Some("22".to_string()),
            jumps: Vec::new(),
        };
        assert_eq!(host.destination(), "web");
    }

    #[test]
    fn splits_quoted_arguments() {
        assert_eq!(
            split_arguments(r#"a "b c"  'd # e' f"#),
            ["a", "b c", "d # e", "f"]
        );
    }

    #[test]
    fn trailing_comment_ends_the_value() {
        assert_eq!(aliases_from("Host web db # production\n"), ["web", "db"]);
        assert_eq!(split_arguments("a#b # c"), ["a#b"]);
    }

    #[test]
    fn aliases_differing_only_in_case_are_one_host() {
        assert_eq!(aliases_from("Host Web\nHost web\n"), ["Web"]);
    }

    #[test]
    fn first_of_proxy_command_and_proxy_jump_wins() {
        let text = "Host ssm\n  ProxyCommand aws ssm start-session\nHost *\n  ProxyJump bastion\n";
        let hosts = hosts_from(text);
        assert!(hosts[0].jumps.is_empty());
    }

    #[test]
    fn glob_matching() {
        assert!(glob_matches("*", ""));
        assert!(glob_matches("*.internal", "db.internal"));
        assert!(glob_matches("web-?", "web-1"));
        assert!(glob_matches("a*b*c", "aXbYbZc"));
        assert!(!glob_matches("web-?", "web-10"));
        assert!(!glob_matches("*.internal", "internal"));
    }

    /// Writes `files` (relative path, contents) into a fresh folder, loads `config` from it, then deletes it.
    fn load_with_files(test_name: &str, files: &[(&str, &str)]) -> Vec<Host> {
        let ssh_dir =
            std::env::temp_dir().join(format!("sss-test-{test_name}-{}", std::process::id()));
        for (relative_path, contents) in files {
            let path = ssh_dir.join(relative_path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        let hosts = load(&ssh_dir.join("config")).unwrap();
        fs::remove_dir_all(&ssh_dir).unwrap();
        hosts
    }

    #[test]
    fn follows_include_with_glob() {
        let hosts = load_with_files(
            "glob",
            &[
                (
                    "config",
                    "Include config.d/*.conf missing.conf\nHost main\n",
                ),
                ("config.d/b.conf", "Host from-b\n"),
                ("config.d/a.conf", "Host from-a\n"),
                ("config.d/skip.txt", "Host skipped\n"),
            ],
        );
        let aliases: Vec<&str> = hosts.iter().map(|host| host.alias.as_str()).collect();
        assert_eq!(aliases, ["from-a", "from-b", "main"]);
    }

    #[test]
    fn settings_after_include_belong_to_the_including_block() {
        let hosts = load_with_files(
            "scope",
            &[
                (
                    "config",
                    "Include extra\nUser everyone\nHost web\n  Include extra\n  Port 2222\n",
                ),
                ("extra", "Host other\n"),
            ],
        );
        let web = hosts.iter().find(|host| host.alias == "web").unwrap();
        let other = hosts.iter().find(|host| host.alias == "other").unwrap();
        assert_eq!(web.user.as_deref(), Some("everyone"));
        assert_eq!(web.port.as_deref(), Some("2222"));
        assert_eq!(other.port, None);
    }

    #[test]
    fn include_inside_host_block_applies_only_to_that_host() {
        let hosts = load_with_files(
            "nested",
            &[
                ("config", "Host web\n  Include web.conf\nHost db\n"),
                ("web.conf", "User deploy\nHost unreachable\n  User nobody\n"),
            ],
        );
        let aliases: Vec<&str> = hosts.iter().map(|host| host.alias.as_str()).collect();
        assert_eq!(aliases, ["web", "db"]);
        assert_eq!(hosts[0].user.as_deref(), Some("deploy"));
        assert_eq!(hosts[1].user, None);
    }
}
