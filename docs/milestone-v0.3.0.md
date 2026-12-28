# v0.3.0 alpha TUI milestone

The v0.3.0 milestone makes the terminal file browser a practical daily tool and gives helloShell's custom TUI a clear command surface.

## Browser

- Two-pane directory and file preview with filter, keyboard navigation, and path selection.
- Create files and directories without replacing existing paths.
- Rename items without overwriting a destination.
- Delete files or empty folders only after explicit confirmation.
- Toggle hidden files and open an in-browser key guide.

## Other commands

- `find pattern [path]` searches names case-insensitively with bounded depth and result count.
- `tree [path]` shows a bounded directory view.
- `commands` displays the command groups.
- A compact ribbon prompt shows location, Git state, exit code, and long command duration.

## Build verification

`cargo check --offline` succeeds on Linux. Native runtime checks for BSD, illumos, and OpenBSD are not part of this milestone yet.
