# Changelog

All notable changes to sss are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

<!-- ## Unreleased -->

## 1.3.0 (2026-12-23)

- `--fullscreen` uses the whole terminal instead of a few lines below the prompt.

## 1.2.0 (2026-12-23)

- `#sss Pinned` keeps a host at the top of the unfiltered list and marks it with `•`.

## 1.1.1 (2026-12-22)

- The picker no longer flickers when it redraws.
- The hidden count on the bottom line starts with a plus, so it doesn't read as part of the match count.

## 1.1.0 (2026-12-22)

- Ctrl+Backspace and Alt+Backspace delete a word.
- Left, Right, Home, End and Delete edit anywhere in the filter, and Ctrl or Alt with Left or Right moves by word.

## 1.0.0 (2026-12-22)

- Name, tag and hide hosts with `#sss` lines in your ssh config.
- A title row names the columns, so the Via column no longer starts with "via".
- Columns that no host has anything in are left out.
- The selected row is highlighted across the full width.
- The mouse wheel moves the selection.
- Words after `sss` start the filter, and an exact host alias runs `ssh` straight away.
- Anything after `--` is passed on to `ssh`.
- `-F <file>` reads another ssh config, like `ssh -F`.
- The bottom line also shows how many hosts are hidden.
- Click selects a host, and double-click runs `ssh` for it.

## 0.1.0 (2026-12-22)

- First release: pick a host from `~/.ssh/config`, filter the list as you type, and press Enter to run `ssh` for it.
