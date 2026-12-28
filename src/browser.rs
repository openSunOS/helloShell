use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

struct Terminal(libc::termios);
impl Terminal {
    fn enter() -> io::Result<Self> {
        let mut original = std::mem::MaybeUninit::uninit();
        if unsafe { libc::tcgetattr(0, original.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let original = unsafe { original.assume_init() };
        let mut raw = original;
        raw.c_lflag &= !(libc::ICANON | libc::ECHO);
        raw.c_cc[libc::VMIN] = 1;
        raw.c_cc[libc::VTIME] = 0;
        if unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, &raw) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(original))
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        unsafe {
            libc::tcsetattr(0, libc::TCSAFLUSH, &self.0);
        }
    }
}

fn entries(path: &Path, filter: &str, hidden: bool) -> io::Result<Vec<PathBuf>> {
    let mut result = fs::read_dir(path)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|entry| {
            entry
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|name| {
                    (hidden || !name.starts_with('.'))
                        && name.to_lowercase().contains(&filter.to_lowercase())
                })
        })
        .collect::<Vec<_>>();
    result.sort_by_key(|entry| {
        (
            !entry.is_dir(),
            entry.file_name().unwrap_or_default().to_os_string(),
        )
    });
    Ok(result)
}

fn preview(path: &Path) -> Vec<String> {
    if path.is_dir() {
        return entries(path, "", true)
            .unwrap_or_default()
            .into_iter()
            .take(10)
            .map(|p| {
                format!(
                    "{}{}",
                    if p.is_dir() { "▸ " } else { "  " },
                    p.file_name().unwrap_or_default().to_string_lossy()
                )
            })
            .collect();
    }
    fs::read_to_string(path)
        .map(|text| text.lines().take(10).map(str::to_owned).collect())
        .unwrap_or_else(|_| vec!["Binary file or unreadable preview".into()])
}

fn create_item(input: &mut impl Read, out: &mut impl Write, cwd: &Path) -> io::Result<()> {
    let mut name = String::new();
    write!(out, "\r\nNew item name (Enter cancels): ")?;
    out.flush()?;
    loop {
        let mut byte = [0];
        input.read_exact(&mut byte)?;
        match byte[0] {
            b'\r' | b'\n' => break,
            3 | 27 => return Ok(()),
            8 | 127 => {
                name.pop();
            }
            value if (32..127).contains(&value) => name.push(value as char),
            _ => {}
        }
        write!(out, "\r\x1b[2KNew item name: {name}")?;
        out.flush()?;
    }
    if name.is_empty() {
        return Ok(());
    }
    let path = cwd.join(&name);
    if path.exists() {
        write!(out, "\r\nAlready exists: {name}\r\n")?;
        return Ok(());
    }
    write!(out, "\r\n[f]ile or [d]irectory? ")?;
    out.flush()?;
    let mut choice = [0];
    input.read_exact(&mut choice)?;
    match choice[0] {
        b'f' | b'F' => {
            fs::File::create(&path)?;
        }
        b'd' | b'D' => {
            fs::create_dir(&path)?;
        }
        _ => return Ok(()),
    }
    Ok(())
}

fn ask_name(
    input: &mut impl Read,
    out: &mut impl Write,
    prompt: &str,
) -> io::Result<Option<String>> {
    let mut name = String::new();
    write!(out, "\r\n{prompt} (Enter cancels): ")?;
    out.flush()?;
    loop {
        let mut byte = [0];
        input.read_exact(&mut byte)?;
        match byte[0] {
            b'\r' | b'\n' => break,
            3 | 27 => return Ok(None),
            8 | 127 => {
                name.pop();
            }
            value if (32..127).contains(&value) => name.push(value as char),
            _ => {}
        }
        write!(out, "\r\x1b[2K{prompt}: {name}")?;
        out.flush()?;
    }
    Ok((!name.is_empty()).then_some(name))
}

pub fn browse(start: &Path) -> io::Result<Option<PathBuf>> {
    let _terminal = Terminal::enter()?;
    let mut cwd = fs::canonicalize(start).unwrap_or_else(|_| start.to_owned());
    let mut filter = String::new();
    let mut hidden = false;
    let mut selected = 0usize;
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut out = io::stdout();
    loop {
        let items = entries(&cwd, &filter, hidden).unwrap_or_default();
        if selected >= items.len() {
            selected = items.len().saturating_sub(1);
        }
        let width = std::env::var("COLUMNS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(80)
            .clamp(50, 180);
        let height = std::env::var("LINES")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(24)
            .clamp(12, 80);
        write!(
            out,
            "\x1b[2J\x1b[H\x1b[1;38;5;45m helloShell / BROWSE \x1b[0m\r\n{}\r\nFilter: {}  Hidden: {}\r\n\r\n",
            cwd.display(),
            filter,
            if hidden { "on" } else { "off" }
        )?;
        let pane = width / 2;
        let rows = height.saturating_sub(8);
        for row in 0..rows {
            let left = items
                .get(row)
                .map(|p| {
                    let name = format!(
                        "{}{}",
                        if p.is_dir() { "▸ " } else { "  " },
                        p.file_name().unwrap_or_default().to_string_lossy()
                    );
                    if row == selected {
                        format!("\x1b[7m{name}\x1b[0m")
                    } else {
                        name
                    }
                })
                .unwrap_or_default();
            let right = items
                .get(selected)
                .map(|p| preview(p).get(row).cloned().unwrap_or_default())
                .unwrap_or_default();
            write!(out, "{left:<pane$} │ {right}\r\n")?;
        }
        write!(
            out,
            "\r\n↑/↓ move  Enter open/select  Backspace parent  n create  r rename  d delete  . hidden  ? help  Esc quit"
        )?;
        out.flush()?;
        let mut byte = [0];
        input.read_exact(&mut byte)?;
        match byte[0] {
            3 => return Ok(None),
            b'\r' | b'\n' => {
                if let Some(item) = items.get(selected) {
                    if item.is_dir() {
                        cwd = item.clone();
                        selected = 0;
                    } else {
                        return Ok(Some(item.clone()));
                    }
                }
            }
            127 | 8 => {
                if filter.is_empty() {
                    if let Some(parent) = cwd.parent() {
                        cwd = parent.to_owned();
                        selected = 0;
                    }
                } else {
                    filter.pop();
                    selected = 0;
                }
            }
            27 => {
                let mut sequence = [0; 2];
                if input.read_exact(&mut sequence).is_ok() && sequence[0] == b'[' {
                    match sequence[1] {
                        b'A' => selected = selected.saturating_sub(1),
                        b'B' => selected = (selected + 1).min(items.len().saturating_sub(1)),
                        _ => {}
                    }
                } else {
                    return Ok(None);
                }
            }
            b'n' => create_item(&mut input, &mut out, &cwd)?,
            b'.' => {
                hidden = !hidden;
                selected = 0;
            }
            b'?' => {
                write!(out, "\r\nBrowse keys: arrows move; Enter opens/selects; Backspace goes up; type filters; n creates; r renames; d deletes after confirmation; . toggles hidden files. Press a key to return.")?;
                out.flush()?;
                let mut pause = [0];
                input.read_exact(&mut pause)?;
            }
            b'r' => {
                if let Some(item) = items.get(selected) {
                    if let Some(name) = ask_name(&mut input, &mut out, "Rename to")? {
                        let destination = cwd.join(name);
                        if destination.exists() {
                            write!(out, "\r\nAlready exists. Press a key.")?;
                            out.flush()?;
                            let mut pause = [0];
                            input.read_exact(&mut pause)?;
                        } else {
                            fs::rename(item, destination)?;
                        }
                    }
                }
            }
            b'd' => {
                if let Some(item) = items.get(selected) {
                    write!(
                        out,
                        "\r\nDelete {}? [y/N] ",
                        item.file_name().unwrap_or_default().to_string_lossy()
                    )?;
                    out.flush()?;
                    let mut answer = [0];
                    input.read_exact(&mut answer)?;
                    if answer[0] == b'y' || answer[0] == b'Y' {
                        if item.is_dir() {
                            fs::remove_dir(item)?;
                        } else {
                            fs::remove_file(item)?;
                        }
                        selected = selected.saturating_sub(1);
                    }
                }
            }
            b'\t' => {}
            byte if (32..127).contains(&byte) => {
                filter.push(byte as char);
                selected = 0;
            }
            _ => {}
        }
    }
}
