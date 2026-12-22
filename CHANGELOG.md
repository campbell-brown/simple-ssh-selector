# Changelog

All notable changes to sss are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

- Name, tag and hide hosts with `#sss Name`, `#sss Tags` and `#sss Hidden` lines in your ssh config.
  sss prints a warning for a `#sss` line it does not understand, then opens as usual.
- A title row names the columns, so the Via column no longer starts with "via".
- Columns that no host has anything in are left out.
- The selected row is highlighted across the full width.
- The mouse wheel moves the selection.
- `-F <file>` (or `--config <file>`) reads another ssh config instead of `~/.ssh/config`, and passes it on to `ssh`.

## 0.1.0 (2026-12-22)

- First release: pick a host from `~/.ssh/config`, filter the list as you type, and press Enter to run `ssh` for it.
