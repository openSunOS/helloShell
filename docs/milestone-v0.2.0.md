# v0.2.0 alpha milestone

This milestone makes helloShell functions useful for composing `.hsh` scripts. Functions can return one value, and callers can assign it without shell string evaluation. It also adds a parse-only script check.

## Acceptance

- `return value` exits a function, including from nested `if` and `for` blocks.
- `let result = function(arg1, arg2)` assigns the returned value. Quoted commas, spaces, and shell operators stay inside one argument.
- Function calls restore local variables and have a recursion limit.
- `hellosh --check script.hsh` reports structural syntax errors without executing commands.
- The v0.1.0 interactive shell, prompt, completion, and command behavior continue to pass their tests.
- A clean checkout passes formatting, Clippy, unit tests, smoke tests, and the pseudo-terminal editor test on Linux.

## Verification

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
sh tests/smoke.sh "$(pwd)/target/debug/hellosh"
python3 tests/editor_pty.py
```

Native BSD and illumos execution, full job control, and broader language expressions remain outside this alpha milestone. The CI workflow type-checks FreeBSD, NetBSD, and illumos targets.
