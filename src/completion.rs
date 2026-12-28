use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const BUILTINS: &[&str] = &[
    "cd", "print", "let", "export", "alias", "unalias", "try", "capture", "history", "jobs",
    "wait", "help", "exit", "run", "complete",
];

pub fn candidates(line: &str) -> Vec<String> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    let prefix = if line.ends_with(char::is_whitespace) {
        ""
    } else {
        parts.last().copied().unwrap_or("")
    };
    let before = parts
        .len()
        .saturating_sub(usize::from(!line.ends_with(char::is_whitespace)));
    let command_position = before == 0
        || (before == 1
            && matches!(
                parts.first().copied(),
                Some("sudo" | "doas" | "pfexec" | "run")
            ));
    let mut found = BTreeSet::new();
    if command_position && !prefix.contains('/') {
        for name in BUILTINS {
            if name.starts_with(prefix) {
                found.insert((*name).to_owned());
            }
        }
        for name in os_commands() {
            if name.starts_with(prefix) {
                found.insert((*name).to_owned());
            }
        }
        if let Some(path) = env::var_os("PATH") {
            for dir in env::split_paths(&path) {
                if let Ok(entries) = fs::read_dir(dir) {
                    for entry in entries.flatten() {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if name.starts_with(prefix) && is_executable(&entry.path()) {
                            found.insert(name);
                        }
                    }
                }
            }
        }
    }
    if !command_position && !prefix.contains('/') {
        let command = parts
            .iter()
            .copied()
            .find(|part| !matches!(*part, "sudo" | "doas" | "pfexec" | "run" | "try"));
        if let Some(command) = command {
            for option in subcommands(command) {
                if option.starts_with(prefix) {
                    found.insert((*option).into());
                }
            }
        }
    }
    let (parent, name) = match prefix.rsplit_once('/') {
        Some((parent, name)) => (
            PathBuf::from(if parent.is_empty() { "/" } else { parent }),
            name,
        ),
        None => (PathBuf::from("."), prefix),
    };
    let parent = expand_home(&parent);
    if let Ok(entries) = fs::read_dir(parent) {
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if file.starts_with(name) {
                let value = if let Some((base, _)) = prefix.rsplit_once('/') {
                    format!("{base}/{file}")
                } else {
                    file
                };
                let value = if entry.path().is_dir() {
                    format!("{value}/")
                } else {
                    value
                };
                found.insert(value);
            }
        }
    }
    found.into_iter().take(100).collect()
}

fn expand_home(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text == "~" {
        return env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| path.to_owned());
    }
    if let Some(rest) = text.strip_prefix("~/") {
        if let Some(home) = env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    path.to_owned()
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn os_commands() -> &'static [&'static str] {
    match env::consts::OS {
        "illumos" | "solaris" => &[
            "pfexec", "zfs", "zpool", "svcadm", "svcs", "dladm", "ipadm", "pkg", "beadm",
        ],
        "freebsd" | "openbsd" | "netbsd" => &["doas", "pkg", "service", "ifconfig", "jexec"],
        "linux" => &[
            "sudo",
            "systemctl",
            "journalctl",
            "ip",
            "apt",
            "pacman",
            "dnf",
            "zypper",
        ],
        _ => &[],
    }
}

fn subcommands(command: &str) -> &'static [&'static str] {
    match command {
        "git" => &[
            "status", "add", "commit", "push", "pull", "fetch", "switch", "branch", "log", "diff",
            "restore",
        ],
        "zfs" => &[
            "list", "get", "set", "create", "destroy", "snapshot", "send", "receive",
        ],
        "zpool" => &["list", "status", "create", "import", "export", "scrub"],
        "svcadm" => &["enable", "disable", "restart", "refresh", "clear"],
        "systemctl" => &[
            "status",
            "start",
            "stop",
            "restart",
            "enable",
            "disable",
            "list-units",
        ],
        "journalctl" => &["--boot", "--follow", "--unit", "--since", "--priority"],
        "apt" | "pkg" => &["install", "remove", "update", "search", "list", "upgrade"],
        "pacman" => &["-S", "-R", "-Q", "-Syu"],
        "dnf" | "zypper" => &["install", "remove", "update", "search", "info"],
        "service" => &["start", "stop", "restart", "status"],
        "ip" => &["address", "link", "route", "neighbor"],
        "dladm" => &["show-link", "show-phys", "create-vnic", "delete-vnic"],
        "ipadm" => &["show-addr", "show-if", "create-addr", "delete-addr"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_complete_at_command_position() {
        assert!(candidates("pri").contains(&"print".into()));
        assert!(candidates("sudo pri").contains(&"print".into()));
    }

    #[test]
    fn arguments_do_not_suggest_builtins() {
        assert!(!candidates("echo pri").contains(&"print".into()));
    }

    #[test]
    fn os_command_subcommands_are_suggested() {
        assert!(candidates("systemctl sta").contains(&"status".into()));
        assert!(candidates("sudo zfs sna").contains(&"snapshot".into()));
    }
}
