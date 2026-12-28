use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const BUILTINS: &[&str] = &[
    "cd", "print", "let", "export", "alias", "unalias", "try", "capture", "history", "jobs",
    "wait", "help", "exit", "run", "complete", "pwd", "mkdir", "touch", "cp", "mv", "rm", "which",
    "clear", "cat", "ls", "banner", "commands", "tree", "browse", "find",
];

struct Context {
    completed: Vec<String>,
    prefix: String,
    start: usize,
}

fn context(line: &str) -> Context {
    let mut completed = Vec::new();
    let mut word = String::new();
    let mut active = false;
    let mut quote = None;
    let mut escaped = false;
    let mut start = 0;
    for (index, ch) in line.char_indices() {
        if escaped {
            word.push(ch);
            escaped = false;
            active = true;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            active = true;
            continue;
        }
        if quote == Some(ch) {
            quote = None;
            continue;
        }
        if quote.is_none() && matches!(ch, '\'' | '"') {
            quote = Some(ch);
            active = true;
            continue;
        }
        if ch.is_whitespace() && quote.is_none() {
            if active {
                completed.push(std::mem::take(&mut word));
                active = false;
            }
            start = index + ch.len_utf8();
            continue;
        }
        word.push(ch);
        active = true;
    }
    Context {
        completed,
        prefix: if active { word } else { String::new() },
        start,
    }
}

pub fn replacement_start(line: &str) -> usize {
    context(line).start
}

fn escape_candidate(value: &str) -> String {
    let mut escaped = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/' | '~' | ':') {
            escaped.push(ch);
        } else {
            escaped.push('\\');
            escaped.push(ch);
        }
    }
    escaped
}

pub fn candidates(line: &str) -> Vec<String> {
    let context = context(line);
    let prefix = context.prefix.as_str();
    let before = context.completed.len();
    let command_position = before == 0
        || (before == 1
            && matches!(
                context.completed.first().map(String::as_str),
                Some("sudo" | "doas" | "pfexec" | "run" | "try")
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
                        let Ok(name) = entry.file_name().into_string() else {
                            continue;
                        };
                        if !name.chars().any(char::is_control)
                            && name.starts_with(prefix)
                            && is_executable(&entry.path())
                        {
                            found.insert(name);
                        }
                    }
                }
            }
        }
    }
    if !command_position && !prefix.contains('/') {
        let command = context
            .completed
            .iter()
            .map(String::as_str)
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
            let Ok(file) = entry.file_name().into_string() else {
                continue;
            };
            if !file.chars().any(char::is_control) && file.starts_with(name) {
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
    found
        .into_iter()
        .take(100)
        .map(|value| escape_candidate(&value))
        .collect()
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
        "freebsd" => &[
            "doas", "su", "pkg", "service", "sysrc", "ifconfig", "jexec", "jail", "pfctl", "zfs",
            "zpool",
        ],
        "openbsd" => &[
            "doas",
            "pkg_add",
            "pkg_delete",
            "pkg_info",
            "rcctl",
            "ifconfig",
            "route",
            "pfctl",
        ],
        "netbsd" => &[
            "doas",
            "pkgin",
            "pkg_admin",
            "pkg_info",
            "service",
            "ifconfig",
            "npfctl",
        ],
        "linux" => &[
            "sudo",
            "systemctl",
            "journalctl",
            "ip",
            "nmcli",
            "apt",
            "apt-get",
            "pacman",
            "dnf",
            "yum",
            "zypper",
            "apk",
            "emerge",
            "xbps-install",
            "xbps-query",
            "flatpak",
            "snap",
            "nix",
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
        "apt" => &["install", "remove", "update", "search", "list", "upgrade"],
        "apt-get" => &["install", "remove", "update", "upgrade", "purge"],
        "pkg" if matches!(env::consts::OS, "illumos" | "solaris") => &[
            "install",
            "uninstall",
            "update",
            "image-update",
            "list",
            "info",
            "search",
            "publisher",
        ],
        "pkg" if env::consts::OS == "freebsd" => &[
            "install", "remove", "update", "upgrade", "search", "info", "audit", "version",
        ],
        "pkg" => &["install", "remove", "update", "search", "list", "upgrade"],
        "pkgin" => &[
            "install", "remove", "update", "upgrade", "search", "show", "list",
        ],
        "pkg_add" => &["-v", "-n", "-u", "-r", "-l"],
        "pkg_delete" => &["-n", "-r", "-x"],
        "pkg_info" => &["-a", "-e", "-Q", "-W"],
        "rcctl" => &[
            "check", "get", "set", "enable", "disable", "start", "stop", "restart",
        ],
        "sysrc" => &["-a", "-e", "-n", "-f"],
        "jail" => &["-c", "-m", "-r", "-s", "-v"],
        "pfctl" => &["-s", "-f", "-e", "-d", "-t", "-T"],
        "npfctl" => &["show", "reload", "flush", "validate", "rule"],
        "ipadm" => &[
            "show-addr",
            "show-if",
            "show-ip",
            "create-addr",
            "delete-addr",
        ],
        "dladm" => &[
            "show-link",
            "show-phys",
            "show-aggr",
            "show-vnic",
            "create-vnic",
        ],
        "beadm" => &["list", "create", "activate", "destroy", "mount", "unmount"],
        "pacman" => &["-S", "-R", "-Q", "-Syu"],
        "dnf" | "yum" | "zypper" => &["install", "remove", "update", "search", "info"],
        "apk" => &["add", "del", "update", "upgrade", "search", "info"],
        "emerge" => &["--ask", "--sync", "--search", "--pretend", "--unmerge"],
        "xbps-install" => &["-S", "-u", "-R", "-n", "-f"],
        "xbps-query" => &["-Rs", "-l", "-p", "-R"],
        "flatpak" => &["install", "uninstall", "update", "search", "list", "run"],
        "snap" => &["install", "remove", "refresh", "search", "list", "run"],
        "nix" => &["build", "develop", "shell", "run", "search", "profile"],
        "service" => &["start", "stop", "restart", "status"],
        "ip" => &["address", "link", "route", "neighbor"],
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

    #[test]
    fn try_prefix_completes_command_names() {
        assert!(candidates("try pri").contains(&"print".into()));
    }

    #[test]
    fn completion_escapes_spaces_and_recognizes_escaped_prefixes() {
        let dir = env::temp_dir().join(format!("hellosh-completion-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a b.txt"), "").unwrap();
        fs::write(dir.join("a\nb.txt"), "").unwrap();
        let prefix = format!("cat {}/a", dir.display());
        let candidate = format!("{}/a\\ b.txt", dir.display());
        assert!(candidates(&prefix).contains(&candidate));
        let escaped_prefix = format!("cat {}/a\\ b", dir.display());
        assert!(candidates(&escaped_prefix).contains(&candidate));
        assert_eq!(replacement_start("cat a\\ b"), 4);
        assert!(!candidates(&prefix)
            .iter()
            .any(|candidate| candidate.contains('\n')));
        fs::remove_dir_all(dir).unwrap();
    }
}
