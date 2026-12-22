# sss (simple SSH selector)

[![CI](https://github.com/campbell-brown/simple-ssh-selector/actions/workflows/ci.yml/badge.svg)](https://github.com/campbell-brown/simple-ssh-selector/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/campbell-brown/simple-ssh-selector)](https://github.com/campbell-brown/simple-ssh-selector/releases/latest)
[![License](https://img.shields.io/github/license/campbell-brown/simple-ssh-selector)](LICENSE)

sss lists the hosts in your `~/.ssh/config` and runs `ssh` for the one you pick.
Type to filter the list, then press Enter.

```text
>
  Host      Destination      Via
▸ prod-db   admin@10.0.4.12  jump-1
  prod-web  deploy@10.0.2.5
  prod-api  admin@10.9.0.7   jump-1 → jump-2
  3/3
```

- It opens in a few lines below your prompt and erases itself when it closes, so your scrollback stays as it was.
  With `--fullscreen`, it fills the whole terminal, and your scrollback still stays as it was.
- When the filter is empty, pinned hosts are listed first, then hosts you picked recently.
- Hosts that connect through jump hosts (`ProxyJump`) show the route ssh takes, in order.
- You can name, tag, pin and hide hosts with [settings for sss](#settings-for-sss) in your ssh config.

## Install

> [!IMPORTANT]
> sss runs the `ssh` command, so OpenSSH must be on your `PATH`.

The install scripts download the latest release and check it against its published checksums.
To update sss, run the same command again.

### Linux and macOS

For x86_64 Linux and Apple Silicon Macs. This installs sss into `~/.local/bin`:

```bash
curl -fsSL https://raw.githubusercontent.com/campbell-brown/simple-ssh-selector/main/install.sh | bash
```

### Windows

This installs sss into `%LOCALAPPDATA%\Programs\sss` and adds that folder to your `PATH`:

```powershell
irm https://raw.githubusercontent.com/campbell-brown/simple-ssh-selector/main/install.ps1 | iex
```

### From source

You need a recent stable version of Rust.
Clone this repository, then run this in its folder:

```bash
cargo install --path .
```

### Uninstall

- Linux and macOS: delete `~/.local/bin/sss`.
- Windows: close any ssh sessions started from sss, because Windows cannot delete a running program.
  Then delete the `%LOCALAPPDATA%\Programs\sss` folder and remove it from your `PATH` in "Edit environment variables for your account".
- From source: run `cargo uninstall sss`.

This leaves the history file in place. See [Recent hosts](#recent-hosts) for where it is.

## Usage

Start sss from your terminal:

```bash
sss
```

The top line is the filter, and the line below it names the columns.
The bottom line shows how many hosts match, out of all listed hosts, and how many are [hidden](#settings-for-sss), if any.

| Key | Action |
| --- | --- |
| Type | Filter the hosts. |
| Up, Ctrl+K, Ctrl+P | Move up. |
| Down, Ctrl+J, Ctrl+N | Move down. |
| Mouse wheel | Move up or down. |
| Click | Select a host. |
| Enter, double-click | Run `ssh` for the selected host. |
| Left, Right | Move the cursor in the filter. |
| Ctrl+Left, Ctrl+Right, Alt+Left, Alt+Right | Move the cursor a word. |
| Home, End | Move the cursor to the start or end. |
| Backspace, Delete | Delete a character. |
| Ctrl+Backspace, Alt+Backspace, Ctrl+W | Delete a word. |
| Ctrl+U | Clear the filter. |
| Esc, Ctrl+C | Quit. |

> [!NOTE]
> While sss is open, it takes the mouse from the terminal, so the wheel and clicks act on the list instead of scrolling or selecting text.

Words after `sss` start the filter. An exact host alias, even a hidden one, runs `ssh` straight away.

```bash
sss prod                        # opens the picker, filtered to "prod"
sss prod-db                     # runs ssh for prod-db
sss prod-db -- uptime           # passes everything after -- to ssh
sss -- -L 5432:localhost:5432   # pick a host, then open a tunnel
sss -F ~/work/ssh_config        # use another ssh config, like ssh -F
sss --fullscreen                # use the whole terminal
```

Run `sss --help` to see all options.

### Filtering

The filter matches letters in order, even with gaps between them, so `pdb` finds `prod-db`.
It searches everything shown in each row.
While you type, the best matches are listed first.

Words separated by spaces must each match.
A word can start with a symbol to change how it matches:

| Word | Matches |
| --- | --- |
| `'web` | Hosts that contain `web` exactly, with no gaps. |
| `^prod` | Hosts whose row starts with `prod`: the name, or the alias if there is no name. |
| `!test` | Hosts that do not contain `test`. |

## How sss reads your config

- sss reads `~/.ssh/config`, or the file given with `-F`, and every file it pulls in with `Include`.
  As in OpenSSH, `Include` paths that are not absolute are looked up in `~/.ssh`.
- Each `Host` alias is listed, except patterns with wildcards such as `Host *`, and hosts hidden with `#sss Hidden yes`.
- For each host, sss reads only `HostName`, `User`, `Port`, `ProxyJump` and `ProxyCommand`, plus its own [settings](#settings-for-sss).
- Settings in wildcard blocks such as `Host *` also apply, and as in OpenSSH, the first value found for each setting wins.
- Hosts that use `ProxyCommand` show no jump hosts, because the command decides how to connect.
- `Match` blocks are ignored, because some of their conditions depend on the network or run commands.
- The system-wide config file is not read.

## Settings for sss

sss has settings of its own, which you write in your ssh config as `#sss` lines inside a `Host` block.
ssh reads these lines as comments, so they never change how ssh connects.

| Setting | Value | What it does |
| --- | --- | --- |
| `#sss Name` | Any text, to the end of the line. Double quotes around it are optional. | Shows the text in the Name column. |
| `#sss Tags` | Tags separated by spaces, commas or both. | Shows the tags in the Tags column, separated by commas. |
| `#sss Hidden` | `yes` or `no` (the default). | `yes` leaves the host out of the list. `ssh` still works for it. |
| `#sss Pinned` | `yes` or `no` (the default). | `yes` lists the host at the top, marked with `•`. Pinned hosts keep their config file order. |

- Like ssh's own settings, a `#sss` line applies to every host its `Host` line matches, including wildcards such as `Host git-*`.
  If more than one block sets the same thing for a host, the first one in the file wins.
  So you only need `no` to undo a `yes` from a wildcard block.
  For example, to keep one `git-` host listed while `Host git-*` hides the rest, put `#sss Hidden no` in its own block, above the `Host git-*` block.
- The filter searches names and tags.
- When you type a filter, the best match comes first, pinned or not.
- A host that is both pinned and hidden stays hidden.
- A column appears only when at least one host has something in it.
- `#sss` and the setting names can be written in any case, such as `#SSS name`.
- If sss does not understand a `#sss` line, it prints a warning with the file and line number, then opens as usual.

### Example

```ssh-config
Host prod-db
    #sss Name Production database
    #sss Tags server, prod
    HostName 10.0.4.12
    User admin
    ProxyJump jump-1

Host prod-web
    #sss Tags server
    HostName 10.0.2.5
    User deploy
```

sss shows:

```text
>
  Name                 Host      Destination      Via     Tags
▸ Production database  prod-db   admin@10.0.4.12  jump-1  server, prod
                       prod-web  deploy@10.0.2.5          server
  2/2
```

## Recent hosts

sss remembers the hosts you pick, most recent first, in a plain text file.
When the filter is empty, those hosts are listed after any [pinned](#settings-for-sss) hosts, and the rest follow in config file order.
To reset the order, delete the file.

- Linux: `$XDG_STATE_HOME/sss/history`, which is `~/.local/state/sss/history` by default
- macOS: `~/Library/Application Support/sss/history`
- Windows: `%LOCALAPPDATA%\sss\history`
