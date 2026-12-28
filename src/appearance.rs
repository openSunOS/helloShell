use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Appearance {
    pub banner: String,
    pub icons: bool,
    pub git: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            banner: "compact".into(),
            icons: false,
            git: true,
        }
    }
}

impl Appearance {
    pub fn load() -> Result<Self, String> {
        let Some(home) = env::var_os("HOME") else {
            return Ok(Self::default());
        };
        let path = PathBuf::from(home).join(".config/hellosh/config.toml");
        if !path.exists() {
            return Ok(Self::default());
        }
        Self::parse(&fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?)
    }

    fn parse(input: &str) -> Result<Self, String> {
        let mut config = Self::default();
        let mut section = "";
        for (index, raw) in input.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = &line[1..line.len() - 1];
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| format!("config line {}: expected key = value", index + 1))?;
            let key = key.trim();
            let value = value.trim();
            match (section, key) {
                ("banner", "style") => {
                    let style = value.trim_matches('"');
                    if !matches!(style, "full" | "compact" | "off") {
                        return Err(format!(
                            "config line {}: banner.style must be full, compact, or off",
                            index + 1
                        ));
                    }
                    config.banner = style.into();
                }
                ("prompt", "icons") => {
                    config.icons = match value {
                        "true" => true,
                        "false" => false,
                        _ => {
                            return Err(format!(
                                "config line {}: prompt.icons must be true or false",
                                index + 1
                            ))
                        }
                    };
                }
                ("prompt", "git") => {
                    config.git = match value {
                        "true" => true,
                        "false" => false,
                        _ => {
                            return Err(format!(
                                "config line {}: prompt.git must be true or false",
                                index + 1
                            ))
                        }
                    };
                }
                _ => {
                    return Err(format!(
                        "config line {}: unknown setting {section}.{key}",
                        index + 1
                    ))
                }
            }
        }
        Ok(config)
    }

    pub fn banner(&self) {
        if self.banner == "off" {
            return;
        }
        let os = os_name();
        let host = hostname();
        if self.banner == "full" {
            println!("helloShell {} · Hello my Shell", env!("CARGO_PKG_VERSION"));
            println!("{os} · {host} · type help to begin");
        } else {
            println!("helloShell {} · {os} · {host}", env!("CARGO_PKG_VERSION"));
        }
    }

    pub fn prompt(&self, status: i32, duration: Duration) -> String {
        let user = env::var("USER").unwrap_or_else(|_| "user".into());
        let cwd = env::current_dir().unwrap_or_default();
        let path = short_path(&cwd);
        let lock = if fs::metadata(&cwd)
            .map(|m| m.permissions().readonly())
            .unwrap_or(false)
        {
            " [ro]"
        } else {
            ""
        };
        let mut details = format!("{} {user}@{} {path}{lock}", os_name(), hostname());
        if self.git {
            if let Some((branch, dirty)) = git_state(&cwd) {
                details.push_str(&format!(" ({branch}{})", if dirty { "*" } else { "" }));
            }
        }
        if status != 0 {
            details.push_str(&format!(" [exit {status}]"));
        }
        if duration >= Duration::from_secs(2) {
            details.push_str(&format!(" [{:.1}s]", duration.as_secs_f64()));
        }
        format!("{details}\n{} ", if self.icons { "❯" } else { ">" })
    }
}

fn short_path(path: &Path) -> String {
    if let Some(home) = env::var_os("HOME") {
        if let Ok(rest) = path.strip_prefix(home) {
            return format!("~/{}", rest.display())
                .trim_end_matches('/')
                .to_string();
        }
    }
    path.display().to_string()
}

fn hostname() -> String {
    env::var("HOSTNAME")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            fs::read_to_string("/etc/hostname")
                .ok()
                .map(|s| s.trim().into())
        })
        .unwrap_or_else(|| "host".into())
}

fn os_name() -> String {
    if let Ok(release) = fs::read_to_string("/etc/os-release") {
        for line in release.lines() {
            if let Some(name) = line.strip_prefix("NAME=") {
                return name.trim_matches('"').into();
            }
        }
    }
    env::consts::OS.into()
}

fn timed_git(cwd: &Path, args: &[&str]) -> Option<String> {
    let mut child = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait().ok()? {
            Some(status) if status.success() => {
                let mut output = String::new();
                use std::io::Read;
                child.stdout.take()?.read_to_string(&mut output).ok()?;
                return Some(output.trim().into());
            }
            Some(_) => return None,
            None if start.elapsed() < Duration::from_millis(150) => {
                std::thread::sleep(Duration::from_millis(5))
            }
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn git_state(cwd: &Path) -> Option<(String, bool)> {
    let branch = timed_git(cwd, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let dirty = timed_git(cwd, &["status", "--porcelain", "-uno"])
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    Some((branch, dirty))
}

pub fn print_prompt(config: &Appearance, status: i32, duration: Duration) {
    print!("{}", config.prompt(status, duration));
    let _ = std::io::stdout().flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_parses_known_settings() {
        let config =
            Appearance::parse("[banner]\nstyle = \"off\"\n[prompt]\nicons = true\ngit = false\n")
                .unwrap();
        assert_eq!(config.banner, "off");
        assert!(config.icons);
        assert!(!config.git);
    }

    #[test]
    fn bad_config_is_reported() {
        assert!(Appearance::parse("[prompt]\nicons = maybe").is_err());
    }
}
