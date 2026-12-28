# v0.2.2 bugfix milestone

This release fixes four bugs found while testing the v0.2.1 shell.

- An `else` branch failed to parse if a blank or comment line followed the closing brace. Both separated branches and `} else {` now parse.
- `try command` did not offer command-name completions after `try`.
- A single-line bracketed paste could insert terminal control characters into the editable line. Such pastes are now blocked, alongside multiline pastes.
- A function call missing `)` could be treated as a plain value. It now reports a syntax error when evaluated.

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
