#!/usr/bin/env bash
# Checks every Markdown file with markdownlint-cli2, in Docker. Its settings are in .markdownlint-cli2.yaml.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"

# Git Bash rewrites a container path such as ":/workdir" into a Windows path, which breaks the mount.
# No-op on Linux and macOS.
export MSYS_NO_PATHCONV=1

# Runs as you rather than the image's own user, which may not be able to read your files.
set -x
docker run --rm --user "$(id -u):$(id -g)" -v "$REPO_ROOT:/workdir" davidanson/markdownlint-cli2:v0.25.0 "**/*.md"
