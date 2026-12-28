use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

const LIMIT: usize = 1000;

#[derive(Default)]
pub struct History {
    path: Option<PathBuf>,
    entries: Vec<String>,
}

impl History {
    pub fn load() -> Self {
        let path = env::var_os("HISTFILE").map(PathBuf::from).or_else(|| {
            env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share/hellosh/history"))
        });
        let entries = path
            .as_ref()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| text.lines().map(str::to_owned).collect())
            .unwrap_or_default();
        Self { path, entries }
    }

    pub fn record(&mut self, line: &str) {
        let command = line.trim_end();
        if command.is_empty()
            || line.starts_with(' ')
            || self.entries.last().is_some_and(|last| last == command)
        {
            return;
        }
        self.entries.push(command.to_owned());
        if self.entries.len() > LIMIT {
            self.entries.drain(..self.entries.len() - LIMIT);
        }
        if let Some(path) = &self.path {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            #[cfg(unix)]
            let file = {
                use std::os::unix::fs::OpenOptionsExt;
                OpenOptions::new()
                    .append(true)
                    .create(true)
                    .mode(0o600)
                    .open(path)
            };
            #[cfg(not(unix))]
            let file = OpenOptions::new().append(true).create(true).open(path);
            if let Ok(mut file) = file {
                let _ = writeln!(file, "{command}");
            }
        }
    }

    pub fn display(&self) {
        for (number, entry) in self.entries.iter().enumerate() {
            println!("{:>5}  {entry}", number + 1);
        }
    }

    pub fn entries(&self) -> &[String] {
        &self.entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_and_duplicate_commands_are_skipped() {
        let mut history = History::default();
        history.record("secret");
        history.record("secret");
        history.record(" hidden");
        history.record("public\n");
        assert_eq!(history.entries, ["secret", "public"]);
    }
}
