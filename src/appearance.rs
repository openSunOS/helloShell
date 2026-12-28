use crate::tui;
use serde::Deserialize;
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct FileConfig {
    banner: BannerConfig,
    prompt: PromptConfig,
    interactive: InteractiveConfig,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct BannerConfig {
    style: String,
}
impl Default for BannerConfig {
    fn default() -> Self {
        Self {
            style: "compact".into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PromptConfig {
    icons: bool,
    git: bool,
    theme: String,
    color: String,
}
impl Default for PromptConfig {
    fn default() -> Self {
        Self {
            icons: false,
            git: true,
            theme: "default".into(),
            color: "auto".into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct InteractiveConfig {
    auto_cd: bool,
}
impl Default for InteractiveConfig {
    fn default() -> Self {
        Self { auto_cd: true }
    }
}

#[derive(Clone, Debug)]
pub struct Appearance {
    pub banner: String,
    pub icons: bool,
    pub git: bool,
    pub auto_cd: bool,
    pub theme: String,
    pub color: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            banner: "compact".into(),
            icons: false,
            git: true,
            auto_cd: true,
            theme: "default".into(),
            color: "auto".into(),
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
        let file: FileConfig = toml::from_str(input).map_err(|e| format!("config: {e}"))?;
        if !matches!(file.banner.style.as_str(), "full" | "compact" | "off") {
            return Err("banner.style must be full, compact, or off".into());
        }
        if !matches!(file.prompt.theme.as_str(), "default" | "minimal") {
            return Err("prompt.theme must be default or minimal".into());
        }
        if !matches!(file.prompt.color.as_str(), "auto" | "always" | "never") {
            return Err("prompt.color must be auto, always, or never".into());
        }
        Ok(Self {
            banner: file.banner.style,
            icons: file.prompt.icons,
            git: file.prompt.git,
            auto_cd: file.interactive.auto_cd,
            theme: file.prompt.theme,
            color: file.prompt.color,
        })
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
        let color = tui::color_enabled(&self.color);
        let mut details = String::from("\x1b[38;5;45m◈\x1b[0m ");
        if self.theme != "minimal" {
            details.push_str(&tui::ribbon(
                &format!("{} · {user}", os_name()),
                15,
                60,
                color,
                true,
            ));
            details.push_str(&tui::ribbon(&hostname(), 15, 24, color, false));
        }
        details.push_str(&tui::ribbon(
            &format!("⌂ {path}{lock}"),
            15,
            31,
            color,
            self.theme == "minimal",
        ));
        if self.git {
            if let Some((branch, markers)) = git_state(&cwd) {
                details.push_str(&tui::ribbon(
                    &format!("branch {branch}{markers}"),
                    0,
                    180,
                    color,
                    false,
                ));
            }
        }
        if status != 0 {
            details.push_str(&tui::ribbon(
                &format!("exit {status}"),
                15,
                160,
                color,
                false,
            ));
        }
        if duration >= Duration::from_secs(2) {
            details.push_str(&tui::ribbon(
                &format!("ran {:.1}s", duration.as_secs_f64()),
                0,
                214,
                color,
                false,
            ));
        }
        let marker = if self.icons {
            if status == 0 {
                "❯"
            } else {
                "✘"
            }
        } else if status == 0 {
            "●"
        } else {
            "!"
        };
        format!(
            "{details}\n{} {} ",
            tui::paint("╰─", "1;38;5;45", color),
            tui::paint(marker, "1;38;5;45", color)
        )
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
        .or_else(|| system_identity().map(|(_, _, hostname)| hostname))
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
    // illumos systems usually identify their distribution in /etc/release
    // rather than providing Linux's /etc/os-release file.
    if matches!(env::consts::OS, "illumos" | "solaris") {
        if let Ok(release) = fs::read_to_string("/etc/release") {
            if let Some(name) = release.lines().map(str::trim).find(|line| !line.is_empty()) {
                return name.to_owned();
            }
        }
    }
    system_identity()
        .map(|(system, release, _)| format!("{system} {release}"))
        .unwrap_or_else(|| env::consts::OS.into())
}

fn system_identity() -> Option<(String, String, String)> {
    #[cfg(unix)]
    {
        let mut info = std::mem::MaybeUninit::<libc::utsname>::zeroed();
        if unsafe { libc::uname(info.as_mut_ptr()) } != 0 {
            return None;
        }
        let info = unsafe { info.assume_init() };
        let read = |value: &[libc::c_char]| unsafe {
            std::ffi::CStr::from_ptr(value.as_ptr())
                .to_string_lossy()
                .into_owned()
        };
        Some((
            read(&info.sysname),
            read(&info.release),
            read(&info.nodename),
        ))
    }
    #[cfg(not(unix))]
    {
        None
    }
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
                return Some(output.trim_end().into());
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

fn git_state(cwd: &Path) -> Option<(String, String)> {
    let branch = timed_git(cwd, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let status = timed_git(cwd, &["status", "--porcelain"]).unwrap_or_default();
    Some((branch, git_markers(&status)))
}

fn git_markers(status: &str) -> String {
    let mut staged = false;
    let mut modified = false;
    let mut untracked = false;
    for line in status.lines() {
        let bytes = line.as_bytes();
        if bytes.len() < 2 {
            continue;
        }
        if &bytes[..2] == b"??" {
            untracked = true;
            continue;
        }
        if bytes[0] != b' ' {
            staged = true;
        }
        if bytes[1] != b' ' {
            modified = true;
        }
    }
    format!(
        "{}{}{}",
        if staged { "+" } else { "" },
        if modified { "*" } else { "" },
        if untracked { "?" } else { "" }
    )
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
        assert!(Appearance::parse("[prompt]\nunknown = true").is_err());
        assert!(Appearance::parse("[banner]\nstyle = \"loud\"").is_err());
    }

    #[test]
    fn full_toml_comments_and_minimal_theme_work() {
        let config = Appearance::parse(
            "[prompt]\ntheme = \"minimal\" # short prompt\ncolor = \"never\"\ngit = false\n",
        )
        .unwrap();
        let prompt = config.prompt(3, Duration::ZERO);
        assert!(prompt.contains("[exit 3]"));
        assert!(!prompt.contains('@'));
        assert!(!prompt.contains("\x1b["));
    }

    #[test]
    fn git_status_markers_are_distinct() {
        assert_eq!(git_markers("M  staged\n M edited\n?? new\n"), "+*?");
        assert_eq!(git_markers(""), "");
    }
}
