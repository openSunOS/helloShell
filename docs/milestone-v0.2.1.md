# v0.2.1 reliability milestone

This bugfix release keeps the v0.2.0 language and interactive features while fixing command cleanup and path completion.

## Confirmed bugs fixed

- A pipeline whose later stage failed to start could leave earlier child processes running and untracked. Foreground and background launches now kill and reap children already started when setup fails.
- Completing a filename with spaces could insert it as multiple command arguments. Completion now escapes the inserted word and recognizes spaces the user already escaped or quoted.
- `~/path` completion could produce a path that an external command could not open. Unquoted leading `~` now expands to `HOME` as one argument; quoted `~` stays literal.
- Control characters and invalid UTF-8 filenames are excluded from text completion.

## Verification

Run from a clean checkout:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
sh tests/smoke.sh "$(pwd)/target/debug/hellosh"
python3 tests/editor_pty.py
```

The GitHub CI workflow also type-checks FreeBSD, NetBSD, and illumos targets. Native runtime verification on those systems remains pending.
