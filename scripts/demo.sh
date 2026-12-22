#!/usr/bin/env bash
# Makes demo/demo.gif for the README: builds sss for Linux, then records demo/demo.tape with VHS.
# Both steps run in Docker as the current user, so the files they write belong to you.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"

# Git Bash rewrites a container path such as ":/project" into a Windows path, which breaks the mount.
# No-op on Linux and macOS.
export MSYS_NO_PATHCONV=1

# The same Rust as CI and local builds.
RUST_VERSION="$(sed -n 's/^channel = "\(.*\)"$/\1/p' "$REPO_ROOT/rust-toolchain.toml")"

# Docker Desktop on Windows shows files the container did not make as owned by root, so VHS could not
# overwrite the old gif. Deleting it first works everywhere.
rm -f "$REPO_ROOT/demo/demo.gif"

set -x
# The image's Cargo folder belongs to root, so Cargo keeps its downloads in target/linux instead.
# RUSTUP_TOOLCHAIN uses the image's Rust as it is. Otherwise rust-toolchain.toml makes rustup install components,
# which it cannot do as a user other than root.
docker run --rm --user "$(id -u):$(id -g)" -v "$REPO_ROOT:/project" -w /project \
    -e CARGO_HOME=/project/target/linux/cargo \
    -e CARGO_TARGET_DIR=/project/target/linux \
    -e RUSTUP_TOOLCHAIN="$RUST_VERSION" \
    "rust:$RUST_VERSION-slim-trixie" cargo build --release --locked
docker run --rm --user "$(id -u):$(id -g)" -v "$REPO_ROOT:/project" -w /project \
    ghcr.io/charmbracelet/vhs:v2.0.1 demo/demo.tape
