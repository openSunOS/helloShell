# helloShell

**Hello my Shell** is an experimental shell with familiar commands and a small scripting language. The executable is `hellosh`.

```sh
cargo run -- -c 'print "Hello my Shell"'
cargo run -- example.hsh
```

Current `.hsh` support is intentionally small: one command per line, quoted arguments, `$name` or `${name}` variables, `let name = value`, `run command args`, `cd`, `print`, `exit`, `if`/`else`, and `for`. External commands receive arguments directly. Expanded variables are never reparsed as commands, split into extra arguments, or expanded as globs. Scripts stop on command errors or nonzero exit codes.

```hsh
let project = helloShell
if $project == helloShell {
    print "Building $project"
}
for item in parser prompt scripts {
    print "Next: $item"
}
```

Block closing braces must be on their own line. `else {` must follow the closing brace on the next line. Conditions support a nonempty value, `==`, or `!=`. Loops iterate over whitespace-separated values; quoted values stay together.

This is an early implementation, not yet a general-purpose login shell. Functions, pipelines, redirection, job control, configuration, and the full prompt design are planned but not implemented.

## Language direction

Interactive commands should be quick to type. Scripts should use clear blocks (`fn`, `if`, `for`) and explicit values. Dynamic execution should use an argument array, not `eval` or string concatenation. A future `exec("tool", [arg1, arg2])` API will return structured status and output.
