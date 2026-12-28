# v0.1.0 alpha milestone

helloShell is usable as an experimental interactive shell and as a `.hsh` script runner. The public name is **Hello my Shell**. The executable is `hellosh`; the installer creates `hsh` as a symlink.

## Completed scope

- External commands, argument-safe variables, pipes, input/output redirection, and interactive background jobs.
- `.hsh` variables, exports, functions, conditionals, loops, explicit glob matching, aliases, expected-failure handling, and bounded stdout capture.
- Interactive line editing, history, Tab completion, auto-cd, prompt, banner, and TOML configuration.
- Linux unit, smoke, and pseudo-terminal tests; CI type checks for FreeBSD, NetBSD, and illumos targets.

## Release checks

Run from the repository root:

```sh
cargo fmt --check
cargo clippy --offline --all-targets -- -D warnings
cargo test --offline
cargo build --offline
sh tests/smoke.sh "$(pwd)/target/debug/hellosh"
python3 tests/editor_pty.py
```

## Known limits

This is an alpha, not a POSIX shell replacement. `.hsh` has its own syntax. Full job control, native BSD/illumos runtime testing, OpenBSD builds, dynamic argument completions, and reliable display-width handling in the editor are future work. Linux is the locally verified platform for this milestone.
