use crate::completion;
use crate::history::History;
use std::io::{self, Read, Write};

struct RawMode(libc::termios);
struct RawInput;

impl Read for RawInput {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count =
            unsafe { libc::read(libc::STDIN_FILENO, buffer.as_mut_ptr().cast(), buffer.len()) };
        if count < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(count as usize)
        }
    }
}

fn input_ready(timeout_ms: i32) -> bool {
    let mut fd = libc::pollfd {
        fd: libc::STDIN_FILENO,
        events: libc::POLLIN,
        revents: 0,
    };
    unsafe { libc::poll(&mut fd, 1, timeout_ms) > 0 }
}

impl RawMode {
    fn enter() -> io::Result<Self> {
        let mut original = std::mem::MaybeUninit::<libc::termios>::uninit();
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, original.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let original = unsafe { original.assume_init() };
        let mut raw = original;
        raw.c_iflag &= !(libc::IXON | libc::ICRNL);
        raw.c_lflag &= !(libc::ECHO | libc::ICANON | libc::ISIG | libc::IEXTEN);
        raw.c_cc[libc::VMIN] = 1;
        raw.c_cc[libc::VTIME] = 0;
        if unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &raw) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(original))
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = io::stdout().write_all(b"\x1b[?2004l");
        unsafe {
            libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &self.0);
        }
    }
}

fn read_paste(input: &mut impl Read) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    let end = b"\x1b[201~";
    let mut too_large = false;
    loop {
        let mut byte = [0];
        input.read_exact(&mut byte)?;
        bytes.push(byte[0]);
        if bytes.ends_with(end) {
            bytes.truncate(bytes.len() - end.len());
            break;
        }
        if bytes.len() > 64 * 1024 {
            too_large = true;
            bytes.drain(..bytes.len() - end.len());
        }
    }
    Ok(if too_large {
        None
    } else {
        String::from_utf8(bytes).ok()
    })
}

fn redraw(out: &mut impl Write, prompt: &str, line: &str, cursor: usize) -> io::Result<()> {
    let last_prompt_line = prompt.rsplit('\n').next().unwrap_or(prompt);
    write!(out, "\r\x1b[2K{last_prompt_line}{line}")?;
    let trailing = line[cursor..].chars().count();
    if trailing > 0 {
        write!(out, "\x1b[{trailing}D")?;
    }
    out.flush()
}

fn previous_boundary(line: &str, cursor: usize) -> usize {
    line[..cursor]
        .char_indices()
        .last()
        .map(|(index, _)| index)
        .unwrap_or(0)
}

fn next_boundary(line: &str, cursor: usize) -> usize {
    line[cursor..]
        .chars()
        .next()
        .map(|c| cursor + c.len_utf8())
        .unwrap_or(line.len())
}

fn complete(line: &mut String, cursor: &mut usize, out: &mut impl Write) -> io::Result<()> {
    if *cursor != line.len() {
        return Ok(());
    }
    let candidates = completion::candidates(line);
    if candidates.is_empty() {
        write!(out, "\x07")?;
        return out.flush();
    }
    let start = completion::replacement_start(line);
    let current = &line[start..];
    let common = candidates
        .iter()
        .skip(1)
        .fold(candidates[0].clone(), |prefix, item| {
            prefix
                .chars()
                .zip(item.chars())
                .take_while(|(a, b)| a == b)
                .map(|(c, _)| c)
                .collect()
        });
    if candidates.len() == 1 && candidates[0] != current {
        line.replace_range(start.., &candidates[0]);
        *cursor = line.len();
    } else if common.starts_with(current) && common.len() > current.len() {
        line.replace_range(start.., &common);
        *cursor = line.len();
    } else if candidates.len() > 1 {
        write!(out, "\r\n{}\r\n", candidates.join("  "))?;
    } else if !line.ends_with('/') {
        line.push(' ');
        *cursor = line.len();
    }
    Ok(())
}

pub fn read_line(prompt: &str, history: &History) -> io::Result<Option<String>> {
    let _raw = RawMode::enter()?;
    let mut stdin = RawInput;
    let mut out = io::stdout();
    write!(out, "\x1b[?2004h")?;
    write!(out, "{prompt}")?;
    out.flush()?;
    let mut line = String::new();
    let mut cursor = 0;
    let mut history_index = history.entries().len();
    let mut draft = String::new();
    loop {
        let mut byte = [0u8; 1];
        if stdin.read_exact(&mut byte).is_err() {
            return Ok(None);
        }
        match byte[0] {
            b'\r' | b'\n' => {
                write!(out, "\r\n")?;
                out.flush()?;
                return Ok(Some(line));
            }
            3 => {
                write!(out, "^C\r\n")?;
                out.flush()?;
                return Ok(Some(String::new()));
            }
            4 if line.is_empty() => {
                write!(out, "\r\n")?;
                out.flush()?;
                return Ok(None);
            }
            1 => cursor = 0,
            5 => cursor = line.len(),
            21 => {
                line.clear();
                cursor = 0;
            }
            8 | 127 => {
                if cursor > 0 {
                    let previous = previous_boundary(&line, cursor);
                    line.replace_range(previous..cursor, "");
                    cursor = previous;
                }
            }
            b'\t' => {
                complete(&mut line, &mut cursor, &mut out)?;
            }
            27 => {
                let mut sequence = [0u8; 2];
                if input_ready(40)
                    && stdin.read_exact(&mut sequence[..1]).is_ok()
                    && sequence[0] == b'['
                    && input_ready(40)
                    && stdin.read_exact(&mut sequence[1..]).is_ok()
                {
                    match sequence[1] {
                        b'A' if history_index > 0 => {
                            if history_index == history.entries().len() {
                                draft = line.clone();
                            }
                            history_index -= 1;
                            line = history.entries()[history_index].clone();
                            cursor = line.len();
                        }
                        b'B' if history_index < history.entries().len() => {
                            history_index += 1;
                            line = if history_index == history.entries().len() {
                                draft.clone()
                            } else {
                                history.entries()[history_index].clone()
                            };
                            cursor = line.len();
                        }
                        b'C' => cursor = next_boundary(&line, cursor),
                        b'D' => cursor = previous_boundary(&line, cursor),
                        b'H' => cursor = 0,
                        b'F' => cursor = line.len(),
                        b'2' => {
                            let mut rest = [0; 3];
                            if input_ready(40)
                                && stdin.read_exact(&mut rest).is_ok()
                                && rest == *b"00~"
                            {
                                match read_paste(&mut stdin)? {
                                    Some(paste) if !paste.chars().any(char::is_control) => {
                                        line.insert_str(cursor, &paste);
                                        cursor += paste.len();
                                    }
                                    Some(paste) if paste.contains(['\n', '\r']) => {
                                        write!(
                                            out,
                                            "\r\nMultiline paste blocked; use a .hsh file.\r\n"
                                        )?;
                                    }
                                    Some(_) => {
                                        write!(
                                            out,
                                            "\r\nPaste with control characters blocked.\r\n"
                                        )?;
                                    }
                                    None => {
                                        write!(out, "\r\nPaste too large or invalid UTF-8.\r\n")?;
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            byte if byte >= 32 => {
                let mut bytes = vec![byte];
                let expected = if byte < 128 {
                    1
                } else if byte & 0xe0 == 0xc0 {
                    2
                } else if byte & 0xf0 == 0xe0 {
                    3
                } else if byte & 0xf8 == 0xf0 {
                    4
                } else {
                    0
                };
                for _ in 1..expected {
                    let mut next = [0u8; 1];
                    stdin.read_exact(&mut next)?;
                    bytes.push(next[0]);
                }
                if let Ok(value) = std::str::from_utf8(&bytes) {
                    line.insert_str(cursor, value);
                    cursor += value.len();
                }
            }
            _ => {}
        }
        redraw(&mut out, prompt, &line, cursor)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_cursor_boundaries_are_valid() {
        let text = "aé中";
        assert_eq!(previous_boundary(text, text.len()), 3);
        assert_eq!(previous_boundary(text, 3), 1);
        assert_eq!(next_boundary(text, 1), 3);
    }

    #[test]
    fn completion_replaces_prefix() {
        let mut line = "pri".to_string();
        let mut cursor = line.len();
        complete(&mut line, &mut cursor, &mut Vec::new()).unwrap();
        assert_eq!(line, "print");
    }

    #[test]
    fn completion_replaces_a_quoted_path_with_an_escaped_word() {
        let dir =
            std::env::temp_dir().join(format!("hellosh-editor-completion-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("one file.txt"), "").unwrap();
        let mut line = format!("cat '{}/one f", dir.display());
        let mut cursor = line.len();
        complete(&mut line, &mut cursor, &mut Vec::new()).unwrap();
        assert_eq!(line, format!("cat {}/one\\ file.txt", dir.display()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
