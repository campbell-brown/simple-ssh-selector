# sss

[![CI](https://github.com/campbell-brown/simple-ssh-selector/actions/workflows/ci.yml/badge.svg)](https://github.com/campbell-brown/simple-ssh-selector/actions/workflows/ci.yml)

Pick a host from your `~/.ssh/config` and run `ssh` for it.
Type to filter the list, then press Enter.

```text
>
▸ prod-db-1     admin@10.0.4.12    via bastion-eu
  prod-db-2     admin@10.0.4.13    via bastion-eu
  prod-web      deploy@10.0.2.5
  3/3
```

- It opens in a few lines below your prompt and erases itself when it closes, so your scrollback stays as it was.
- Hosts that use `ProxyJump` show their jump hosts, such as `via gw → bastion`.
- With an empty filter, the hosts you picked most recently are listed first.

## Install

> [!IMPORTANT]
> sss runs the `ssh` command, so OpenSSH must be on your `PATH`.

You need a recent stable version of Rust.
Clone this repository, then run this in its folder:

```sh
cargo install --path .
```

## Use

Run `sss`.

| Key | Action |
| --- | --- |
| Type | Filter the hosts. |
| Up, Ctrl+K, Ctrl+P | Move up. |
| Down, Ctrl+J, Ctrl+N | Move down. |
| Enter | Run `ssh` for the selected host. |
| Backspace | Delete a character. |
| Ctrl+W | Delete a word. |
| Ctrl+U | Clear the filter. |
| Esc, Ctrl+C | Quit. |

The filter is fuzzy and searches each host's alias, user, host name, port and jump hosts.
While you type, the best matches are listed first.
Words separated by spaces must each match.
It supports part of [fzf's search syntax](https://github.com/junegunn/fzf#search-syntax): `'exact`, `^prefix`, `suffix$` and `!exclude`.

## What it reads

sss reads `~/.ssh/config` and the files it pulls in with `Include`.
Each `Host` alias without wildcards is listed.
sss reads only `HostName`, `User`, `Port`, `ProxyJump` and `ProxyCommand`.
Settings from wildcard blocks such as `Host *` are applied to each host, in the same first-value-wins order as OpenSSH.
The system-wide config file is not read.
`Match` blocks are ignored.
Some of their conditions depend on the network or run commands, so sss does not try to evaluate any of them.
Hosts that connect through a `ProxyCommand` are listed without jump hosts, because the command decides how to connect.

The list of recent hosts is kept in a plain text file:

- Linux: `$XDG_STATE_HOME/sss/history`, which is `~/.local/state/sss/history` by default
- macOS: `~/Library/Application Support/sss/history`
- Windows: `%LOCALAPPDATA%\sss\history`
