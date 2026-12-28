# helloShell

**Hello my Shell** is an experimental shell with familiar commands and a small scripting language. The executable is `hellosh`.

```sh
cargo run -- -c 'print "Hello my Shell"'
cargo run -- example.hsh
```

Current `.hsh` support includes one command per line, quoted arguments, `$name` or `${name}` variables, `let name = value`, `export NAME = value`, `run command args`, `cd`, `print`, `exit`, `if`/`else`, `for`, and `fn`. External commands receive arguments directly. Expanded variables are never reparsed as commands, split into extra arguments, or expanded as globs. Scripts stop on command errors or nonzero exit codes.

```hsh
let project = helloShell
if $project == helloShell {
    print "Building $project"
}
for item in parser prompt scripts {
    print "Next: $item"
}
fn greet(name) {
    print "Hello, $name"
}
greet "my shell"
run printf 'hello' | wc -c > count.txt
```

Block closing braces must be on their own line. `else {` must follow the closing brace on the next line. Conditions support a nonempty value, `==`, or `!=`. Loops iterate over whitespace-separated values; quoted values stay together. Function arguments are local to each call.

External commands support `|`, `<`, `>`, and `>>`. Built-ins and functions do not yet support pipes or redirection. Operators inside quotes or variables stay literal. There is no `eval`, command substitution, or semicolon command separator.

## Interactive appearance

On interactive launch, helloShell reads `~/.config/hellosh/config.toml`. This first version accepts the settings below. `hellosh --check-config` reports errors.

```toml
[banner]
style = "compact"

[prompt]
icons = false
git = true
```

The config reader currently supports only these TOML keys and simple values. It is not a general TOML parser. The prompt displays OS, user and host, working directory, Git branch and dirty marker, last exit status, and durations over two seconds. Git probes have a short timeout. ASCII is the default; set `icons = true` to use `❯`.

Interactive launch then reads `/etc/helloshrc` and `~/.helloshrc`, when present. These files currently use helloShell syntax. They can set variables, export environment values, and define functions. Full POSIX shell startup syntax and aliases are not implemented yet.

This is still an early implementation, not yet a general-purpose login shell. Job control, line editing, history, completions, aliases, full TOML support, and OS-specific providers remain to be built.

## Language direction

Interactive commands should be quick to type. Scripts should use clear blocks (`fn`, `if`, `for`) and explicit values. Dynamic execution should use an argument array, not `eval` or string concatenation. A future `exec("tool", [arg1, arg2])` API will return structured status and output.
