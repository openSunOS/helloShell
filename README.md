# helloShell

**Hello my Shell** is an experimental shell with familiar commands and a small scripting language. The executable is `hellosh`; `hsh` is an installed symlink.

## Install

```sh
sh scripts/install.sh
```

The installer builds a release binary in `~/.local/bin` and creates `hsh` as a symlink to `hellosh`. Pass another install prefix as its first argument if needed. Add the prefix's `bin` directory to your `PATH`. The current `main` branch is the v0.3.0 TUI milestone; the latest published tag is v0.2.2.

For a build without installation:

```sh
cargo run -- -c 'print "Hello my Shell"'
cargo run -- example.hsh
```

Current `.hsh` support includes one command per line, quoted arguments, `$name` or `${name}` variables, `let name = value`, `export NAME = value`, `run command args`, `try command args`, `capture name = command args`, `alias`, `cd`, `print`, `exit`, `if`/`else`, `for`, and functions with `return`. External commands receive arguments directly. Expanded variables are never reparsed as commands, split into extra arguments, or expanded as globs. Scripts stop on command errors or nonzero exit codes unless the command uses `try`.

```hsh
let project = helloShell
if $project == helloShell {
    print "Building $project"
}
for item in parser prompt scripts {
    print "Next: $item"
}
for file in glob("src/*.rs") {
    print "Source: $file"
}
fn greet(name) {
    print "Hello, $name"
}
greet "my shell"
fn label(name) {
    return "Hello, $name"
}
let greeting = label("my shell")
print $greeting
run printf 'hello' | wc -c > count.txt
try false
if $status != 0 {
    print "The optional step failed with code $status"
}
capture message = printf 'Hello from a command'
print $message
```

Block closing braces must be on their own line, or written as `} else {`. Blank and comment lines may separate `}` from `else {`. Conditions support a nonempty value, `==`, or `!=`. Loops iterate over whitespace-separated values; quoted values stay together. Function arguments are local to each call.

Functions can return one string value with `return`. Assign a function result using `let result = function(arg1, arg2)`. A call with no `return` yields an empty string. Arguments remain single values after variable expansion, including spaces and shell operators. `return` outside a function is an error. `hellosh --check script.hsh` validates the script's block syntax without running it; runtime errors require execution to detect.

File patterns expand only through `glob("pattern")` in a `for` loop. Matches are sorted, filenames with spaces remain one value, and more than 10,000 matches are rejected. A wildcard typed as an ordinary command argument remains literal.

External commands support `|`, `<`, `>`, and `>>`. Built-ins and functions do not yet support pipes or redirection. Operators inside quotes or variables stay literal. There is no `eval`, command substitution, or semicolon command separator.

In an interactive session, append `&` to start an external command or pipeline in the background. `jobs` lists running and completed jobs, `wait 1` waits for job 1, and `wait` waits for all jobs. Background jobs receive no terminal input and run in a separate process group. Quoted `&` and `&` inside variables stay literal. Background jobs are not accepted in `.hsh` scripts yet; foreground switching and suspend/resume are not implemented.

`capture` accepts an external command or pipeline and stores its stdout as one variable value. It strips trailing newlines and sets `$status`. Captured output is limited to 1 MiB and must be UTF-8. Use `try capture name = command` when failure is expected.

An alias stores an executable and its arguments as values. It can be used at any stage of a pipeline, but its definition cannot contain pipeline or redirection operators. An alias cannot replace a built-in or function.

```hsh
alias ll = ls -la
ll .
unalias ll
```

## Interactive appearance

The current `main` branch prompt uses helloShell's ribbon design: a small diamond identity mark, connected color blocks, branch and command status badges, and a curved two-line input marker. It keeps the Starship-like useful context while using helloShell-specific labels and layout. Nerd Font glyphs are currently shown in the ribbon even when the input marker is ASCII.

On interactive launch, helloShell reads `~/.config/hellosh/config.toml`. This first version accepts the settings below. `hellosh --check-config` reports errors.

```toml
[banner]
style = "compact"

[prompt]
icons = false
git = true
theme = "default" # or "minimal"
color = "auto" # "always" or "never"

[interactive]
auto_cd = true
```

The config is parsed as standard TOML with Serde. Unknown keys and invalid settings are reported by `hellosh --check-config`. The prompt displays OS/kernel release, user and host, working directory, Git branch and `+` (staged), `*` (modified), or `?` (untracked), last exit status, and durations over two seconds. On illumos and Solaris, the OS label is read from `/etc/release` when `/etc/os-release` is unavailable, so distributions such as OpenIndiana and OmniOS show their own name. Hostname falls back to `uname` if environment and hostname files are unavailable. Git probes have a short timeout. Set `icons = true` to use a chevron status marker. `theme = "minimal"` shortens the prompt to the path and status. `color = "auto"` respects terminals and `NO_COLOR`.

## Built-in commands and TUI

`commands` displays the command groups. In addition to normal external programs, helloShell provides `cd`, `pwd`, `print`, `mkdir`, `touch`, `cp`, `mv`, `rm`, `which`, `clear`, `tree`, and `find`. Recursive deletion requires `rm -r`. `find pattern [path]` searches names case-insensitively, up to 16 levels and 5,000 matches.

`browse [path]` opens a two-pane terminal file browser. Type to filter, use Up/Down to select, Enter to open a directory or print a chosen file path, Backspace to go to the parent, and Esc to quit. Press `n` to create an item; enter its name and choose file or directory. Press `r` to rename, `d` to delete after a `y` confirmation, `.` to show or hide dotfiles, and `?` for the key guide. The browser refuses to overwrite existing paths. The file preview shows up to ten text lines or ten directory entries. Folder deletion inside the browser only removes empty folders.

Interactive navigation accepts a directory path by itself, including `..` and `~/folder`. `cd -` returns to the previous directory. `auto_cd = false` disables direct-path navigation.

Interactive history is saved to `~/.local/share/hellosh/history`, or the path in `HISTFILE`. `history` lists entries. Commands beginning with a space and consecutive duplicates are skipped; new history files are created with owner-only permissions on Unix.

The completion engine suggests executable names from `PATH`, built-ins, paths, and OS-specific commands. Press Tab while typing, use `complete git` inside helloShell, or run `hellosh --complete 'git'` from another program. On illumos and Solaris it includes `pfexec`, ZFS, SMF, networking, IPS `pkg`, and boot environment commands, with common subcommands for `pkg`, `ipadm`, `dladm`, and `beadm`. FreeBSD suggestions include `doas`, `pkg`, service and jail tools, PF, and ZFS; OpenBSD includes `doas`, package tools, `rcctl`, and PF; NetBSD includes `doas`, `pkgin`, service tools, and NPF. Linux suggestions cover `sudo`, systemd, networking, and common package managers including apt, pacman, DNF, APK, XBPS, emerge, Flatpak, Snap, and Nix. Filenames with spaces are escaped so they remain one argument. Control characters and non-UTF-8 names are omitted from text completion. Dynamic service and package-name completion is still pending.

The built-in line editor supports Left/Right, Home/End, Up/Down history, Backspace, Ctrl-A, Ctrl-E, Ctrl-U, Ctrl-C, and Ctrl-D. It restores the terminal before launching commands. Terminals with bracketed paste support can paste one line; multiline and control-character pastes are blocked. The editor uses POSIX termios through `libc` and falls back to plain input if raw mode is unavailable.

Interactive launch then reads `/etc/helloshrc` and `~/.helloshrc`, when present. These files currently use helloShell syntax. They can set variables, export environment values, define functions, and define aliases. Full POSIX shell startup syntax is not implemented yet.

This is still an early implementation, not yet a general-purpose login shell. Full job control and dynamic command-specific completion providers remain to be built. The editor's redraw currently assumes one display column per character, so wide Unicode characters and wrapped long lines may not align perfectly.

## Build checks

CI runs formatting, Clippy, tests, and the pseudo-terminal editor test on Linux. It also runs `cargo check` for FreeBSD, NetBSD, and illumos targets. OpenBSD-specific completion support is included, but the installed Rust toolchain does not provide an OpenBSD target, so that platform is not in the cross-check matrix. Cross-checks establish that Rust code type-checks for those targets; native runtime testing and linking still need to be done on each OS.

## Language direction

Interactive commands should be quick to type. Scripts should use clear blocks (`fn`, `if`, `for`) and explicit values. Dynamic execution should use an argument array, not `eval` or string concatenation. A future `exec("tool", [arg1, arg2])` API will return structured status and output.
