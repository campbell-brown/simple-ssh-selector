# Contributing

## Running from source

To build and run the code in this repository instead of an installed sss, run this in its folder:

```bash
cargo run
```

Put arguments after `--`, such as `cargo run -- --help`.

## Checks

CI runs these checks on every push to `main` and every pull request, so run them before pushing.

### Rust

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

### Markdown

This runs markdownlint in Docker. On Windows, run it from Git Bash:

```bash
./scripts/lint-markdown.sh
```

## Changelog

Every functional change needs an entry under `## Unreleased` at the top of `CHANGELOG.md`, in the same commit.
Changes to docs, tests or CI alone do not.
When nothing is unreleased, the heading stays in the file as a comment, `<!-- ## Unreleased -->`, ready to uncomment.

## The demo gif

The gif at the top of the README is made by [VHS](https://github.com/charmbracelet/vhs) from `demo/demo.tape`, with a made-up ssh config in `demo/home` and a fake `ssh` that connects nowhere.
Make it again when the picker's look changes.

This builds sss for Linux and records the gif, both in Docker. On Windows, run it from Git Bash:

```bash
./scripts/demo.sh
```

## Releasing

1. Set the new version in `Cargo.toml`, then run `cargo build` so `Cargo.lock` matches.
   The release build uses `--locked`, so it fails if `Cargo.lock` is out of date.
2. In `CHANGELOG.md`, rename `## Unreleased` to the version and date, such as `## 0.2.0 (2027-01-10)`.
   Add `<!-- ## Unreleased -->` above it, for the next changes.
3. Commit, push to `main`, and wait for CI to pass.
4. Tag that commit and push the tag:

   ```bash
   git tag -a v0.2.0 -m "v0.2.0"
   git push origin v0.2.0
   ```

The Release workflow checks that the tag matches `Cargo.toml` and that `CHANGELOG.md` has the version.
It then builds sss for Windows, Linux and macOS and publishes the release.

To try the builds without publishing, start the Release workflow by hand from the Actions tab.
