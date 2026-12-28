use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, IsTerminal};
use std::process::ExitCode;
use std::time::{Duration, Instant};

mod appearance;
mod browser;
mod completion;
mod editor;
mod history;
mod process;
mod syntax;
mod tui;

use syntax::{call_expression, loop_values, parse_script, valid_name, words, Statement};

#[derive(Default)]
struct Shell {
    vars: HashMap<String, String>,
    aliases: HashMap<String, Vec<String>>,
    history: history::History,
    auto_cd: bool,
    previous_dir: Option<std::path::PathBuf>,
    functions: HashMap<String, (Vec<String>, Vec<Statement>)>,
    call_depth: usize,
    return_value: Option<String>,
    last_status: i32,
    allow_background: bool,
    next_job_id: usize,
    jobs: Vec<JobEntry>,
}

struct JobEntry {
    id: usize,
    command: String,
    process: process::BackgroundJob,
}

impl Shell {
    fn condition(&self, expression: &str) -> Result<bool, String> {
        let parts = words(expression, &self.vars)?;
        match parts.as_slice() {
            [value] => Ok(!value.is_empty() && value != "false"),
            [left, operator, right] if operator == "==" => Ok(left == right),
            [left, operator, right] if operator == "!=" => Ok(left != right),
            _ => Err("expected: if value { or if left == right {".into()),
        }
    }

    fn run_statements(&mut self, statements: &[Statement]) -> Result<bool, String> {
        for statement in statements {
            if self.return_value.is_some() {
                return Ok(true);
            }
            match statement {
                Statement::Command(number, line) => {
                    if !self
                        .execute(line)
                        .map_err(|e| format!("line {number}: {e}"))?
                    {
                        return Ok(false);
                    }
                    if self.last_status != 0 && !line.trim_start().starts_with("try ") {
                        return Err(format!(
                            "line {number}: command exited with {}",
                            self.last_status
                        ));
                    }
                }
                Statement::If(number, condition, then_body, else_body) => {
                    let matches = self
                        .condition(condition)
                        .map_err(|e| format!("line {number}: {e}"))?;
                    if !self.run_statements(if matches { then_body } else { else_body })? {
                        return Ok(false);
                    }
                }
                Statement::For(number, name, values, body) => {
                    let items = loop_values(values, &self.vars)
                        .map_err(|e| format!("line {number}: {e}"))?;
                    let old = self.vars.get(name).cloned();
                    for item in items {
                        self.vars.insert(name.clone(), item);
                        let continue_shell = self.run_statements(body)?;
                        if !continue_shell || self.return_value.is_some() {
                            match old {
                                Some(ref value) => {
                                    self.vars.insert(name.clone(), value.clone());
                                }
                                None => {
                                    self.vars.remove(name);
                                }
                            }
                            return Ok(continue_shell);
                        }
                    }
                    match old {
                        Some(value) => {
                            self.vars.insert(name.clone(), value);
                        }
                        None => {
                            self.vars.remove(name);
                        }
                    }
                }
                Statement::Function(name, params, body) => {
                    self.functions
                        .insert(name.clone(), (params.clone(), body.clone()));
                }
            }
        }
        Ok(true)
    }

    fn execute(&mut self, line: &str) -> Result<bool, String> {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return Ok(true);
        }
        let try_command = line.starts_with("try ");
        let line = line
            .strip_prefix("run ")
            .or_else(|| line.strip_prefix("try "))
            .unwrap_or(line);
        if line == "return" || line.starts_with("return ") {
            if self.call_depth == 0 {
                return Err("return is only valid inside a function".into());
            }
            let values = words(line.strip_prefix("return").unwrap().trim(), &self.vars)?;
            if values.len() > 1 {
                return Err("return accepts one value".into());
            }
            self.return_value = Some(values.into_iter().next().unwrap_or_default());
            self.last_status = 0;
            return Ok(true);
        }
        if let Some(rest) = line.strip_prefix("capture ") {
            let (name, command) = rest
                .split_once('=')
                .ok_or("expected: capture name = command args")?;
            let name = name.trim();
            if !valid_name(name) {
                return Err("invalid capture variable name".into());
            }
            let (status, output) = process::capture(command.trim(), &self.vars, &self.aliases)?;
            self.vars.insert(name.into(), output);
            self.vars.insert("status".into(), status.to_string());
            self.last_status = status;
            return Ok(true);
        }
        if let Some(rest) = line.strip_prefix("alias ") {
            let (name, expansion) = rest
                .split_once('=')
                .ok_or("expected: alias name = command args")?;
            let name = name.trim();
            if !valid_name(name) {
                return Err("invalid alias name".into());
            }
            if matches!(
                name,
                "exit"
                    | "cd"
                    | "print"
                    | "help"
                    | "history"
                    | "complete"
                    | "unalias"
                    | "alias"
                    | "let"
                    | "export"
                    | "run"
                    | "try"
                    | "capture"
                    | "jobs"
                    | "wait"
            ) || self.functions.contains_key(name)
            {
                return Err("alias name conflicts with a built-in or function".into());
            }
            if process::has_operator(expansion.trim(), &self.vars)? {
                return Err("aliases cannot contain pipes or redirection".into());
            }
            let args = words(expansion.trim(), &self.vars)?;
            if args.is_empty() {
                return Err("alias needs a command".into());
            }
            self.aliases.insert(name.into(), args);
            self.last_status = 0;
            return Ok(true);
        }
        if let Some(rest) = line
            .strip_prefix("let ")
            .or_else(|| line.strip_prefix("export "))
        {
            let export = line.starts_with("export ");
            let (name, value) = rest.split_once('=').ok_or("expected: let name = value")?;
            let name = name.trim();
            if !valid_name(name) {
                return Err(format!("invalid variable name: {name}"));
            }
            let value = if let Some((function, args)) = call_expression(value.trim(), &self.vars)? {
                let (continue_shell, value) = self.call_function(&function, &args)?;
                if !continue_shell {
                    return Ok(false);
                }
                value
            } else {
                let values = words(value.trim(), &self.vars)?;
                if values.len() != 1 {
                    return Err("variable value must be one quoted or unquoted word".into());
                }
                values[0].clone()
            };
            self.vars.insert(name.to_owned(), value.clone());
            if export {
                env::set_var(name, &value);
            }
            self.last_status = 0;
            return Ok(true);
        }
        let args = words(line, &self.vars)?;
        if args.is_empty() {
            return Ok(true);
        }
        if self.auto_cd && args.len() == 1 && !process::has_operator(line, &self.vars)? {
            let path = expand_home(&args[0]);
            if path.is_dir() {
                self.change_dir(&path)?;
                return Ok(true);
            }
        }
        if let Some((function, values)) = call_expression(line, &self.vars)? {
            if self.functions.contains_key(&function) {
                let (continue_shell, _) = self.call_function(&function, &values)?;
                return Ok(continue_shell);
            }
        }
        if self.functions.contains_key(&args[0]) {
            if process::has_operator(line, &self.vars)? {
                return Err("function calls cannot use pipes or redirection yet".into());
            }
            let (continue_shell, _) = self.call_function(&args[0], &args[1..])?;
            return Ok(continue_shell);
        }
        if matches!(
            args[0].as_str(),
            "exit"
                | "cd"
                | "print"
                | "help"
                | "history"
                | "complete"
                | "unalias"
                | "jobs"
                | "wait"
                | "pwd"
                | "mkdir"
                | "touch"
                | "cp"
                | "mv"
                | "rm"
                | "which"
                | "clear"
                | "cat"
                | "ls"
        ) && process::has_operator(line, &self.vars)?
        {
            return Err("pipes and redirection currently require external commands".into());
        }
        match args[0].as_str() {
            "exit" => {
                if args.len() > 2 {
                    return Err("exit accepts one status code".into());
                }
                if let Some(code) = args.get(1) {
                    self.last_status = code
                        .parse::<u8>()
                        .map_err(|_| "exit status must be 0 through 255")?
                        as i32;
                }
                return Ok(false);
            }
            "cd" => {
                if args.len() > 2 {
                    return Err("cd accepts one path".into());
                }
                let path = args.get(1).cloned().unwrap_or_else(|| "~".into());
                if path == "-" {
                    let previous = self
                        .previous_dir
                        .clone()
                        .ok_or("cd: no previous directory")?;
                    self.change_dir(&previous)?;
                    println!("{}", env::current_dir().unwrap_or_default().display());
                } else {
                    self.change_dir(&expand_home(&path))?;
                }
            }
            "print" => {
                println!("{}", args[1..].join(" "));
                self.last_status = 0;
            }
            "pwd" => {
                if args.len() != 1 {
                    return Err("pwd takes no arguments".into());
                }
                println!("{}", env::current_dir().unwrap_or_default().display());
                self.last_status = 0;
            }
            "mkdir" => {
                if args.len() < 2 {
                    return Err("usage: mkdir [-p] path...".into());
                }
                let parents = args[1] == "-p";
                let paths = if parents { &args[2..] } else { &args[1..] };
                if paths.is_empty() {
                    return Err("mkdir: missing path".into());
                }
                for path in paths {
                    let result = if parents {
                        fs::create_dir_all(path)
                    } else {
                        fs::create_dir(path)
                    };
                    result.map_err(|e| format!("mkdir: {path}: {e}"))?;
                }
                self.last_status = 0;
            }
            "touch" => {
                if args.len() < 2 {
                    return Err("usage: touch path...".into());
                }
                for path in &args[1..] {
                    if !std::path::Path::new(path).exists() {
                        fs::File::create(path).map_err(|e| format!("touch: {path}: {e}"))?;
                    } else {
                        let file = fs::OpenOptions::new()
                            .write(true)
                            .open(path)
                            .map_err(|e| format!("touch: {path}: {e}"))?;
                        file.set_modified(std::time::SystemTime::now())
                            .map_err(|e| format!("touch: {path}: {e}"))?;
                    }
                }
                self.last_status = 0;
            }
            "cp" | "mv" => {
                if args.len() != 3 {
                    return Err(format!("usage: {} source destination", args[0]));
                }
                let result = if args[0] == "cp" {
                    fs::copy(&args[1], &args[2]).map(|_| ())
                } else {
                    fs::rename(&args[1], &args[2])
                };
                result.map_err(|e| format!("{}: {e}", args[0]))?;
                self.last_status = 0;
            }
            "rm" => {
                if args.len() < 2 {
                    return Err("usage: rm [-r] path...".into());
                }
                let recursive = args[1] == "-r" || args[1] == "-rf" || args[1] == "-fr";
                let paths = if recursive { &args[2..] } else { &args[1..] };
                if paths.is_empty() {
                    return Err("rm: missing path".into());
                }
                for path in paths {
                    let target = std::path::Path::new(path);
                    if target.is_dir() {
                        if !recursive {
                            return Err(format!("rm: {path}: is a directory (use -r)"));
                        }
                        fs::remove_dir_all(target).map_err(|e| format!("rm: {path}: {e}"))?;
                    } else {
                        fs::remove_file(target).map_err(|e| format!("rm: {path}: {e}"))?;
                    }
                }
                self.last_status = 0;
            }
            "which" => {
                if args.len() != 2 {
                    return Err("usage: which command".into());
                }
                let path = env::split_paths(&env::var_os("PATH").unwrap_or_default())
                    .map(|dir| dir.join(&args[1]))
                    .find(|p| p.is_file());
                if let Some(path) = path {
                    println!("{}", path.display());
                    self.last_status = 0;
                } else {
                    self.last_status = 1;
                }
            }
            "clear" => {
                if args.len() != 1 {
                    return Err("clear takes no arguments".into());
                }
                tui::clear();
                self.last_status = 0;
            }
            "banner" => {
                if args.len() > 2 {
                    return Err("usage: banner [full|compact]".into());
                }
                let mut appearance = appearance::Appearance::default();
                if let Some(style) = args.get(1) {
                    appearance.banner = style.clone();
                }
                appearance.banner();
                self.last_status = 0;
            }
            "commands" => {
                tui::page(
                    "helloShell commands",
                    &[
                        "Navigation: cd, pwd, auto-cd, cd -".into(),
                        "Files: ls, cat, mkdir, touch, cp, mv, rm, which".into(),
                        "Shell: print, export, alias, unalias, history, complete".into(),
                        "Jobs: command &, jobs, wait [id]".into(),
                        "Scripts: let, fn, return, if, else, for, glob(), capture, try".into(),
                        "TUI: clear, banner, commands".into(),
                    ],
                );
                self.last_status = 0;
            }
            "tree" => {
                if args.len() > 2 {
                    return Err("usage: tree [path]".into());
                }
                let root = args.get(1).map(String::as_str).unwrap_or(".");
                show_tree(std::path::Path::new(root), "", 0)?;
                self.last_status = 0;
            }
            "find" => {
                if !(2..=3).contains(&args.len()) {
                    return Err("usage: find pattern [path]".into());
                }
                let root = args.get(2).map(String::as_str).unwrap_or(".");
                let mut matches = Vec::new();
                find_paths(
                    std::path::Path::new(root),
                    &args[1].to_lowercase(),
                    0,
                    &mut matches,
                )?;
                if matches.is_empty() {
                    self.last_status = 1;
                } else {
                    for path in matches {
                        println!("{}", path.display());
                    }
                    self.last_status = 0;
                }
            }
            "browse" => {
                let start = args.get(1).map(String::as_str).unwrap_or(".");
                match browser::browse(std::path::Path::new(start))
                    .map_err(|e| format!("browse: {e}"))?
                {
                    Some(path) => {
                        println!("{}", path.display());
                        self.last_status = 0;
                    }
                    None => {
                        self.last_status = 130;
                    }
                }
            }
            "cat" | "ls" => {
                self.last_status = process::run(line, &self.vars, &self.aliases)?;
            }
            "history" => {
                self.history.display();
                self.last_status = 0;
            }
            "complete" => {
                let input = line.strip_prefix("complete ").unwrap_or("");
                for candidate in completion::candidates(input) {
                    println!("{candidate}");
                }
                self.last_status = 0;
            }
            "unalias" => {
                if args.len() != 2 {
                    return Err("expected: unalias name".into());
                }
                self.aliases.remove(&args[1]);
                self.last_status = 0;
            }
            "jobs" => {
                for job in &mut self.jobs {
                    let state = match job.process.poll()? {
                        Some(code) => format!("done ({code})"),
                        None => "running".into(),
                    };
                    println!("[{}] {state}  {}", job.id, job.command);
                }
                self.last_status = 0;
            }
            "wait" => {
                if args.len() > 2 {
                    return Err("wait accepts one job ID".into());
                }
                if let Some(id) = args.get(1) {
                    let id: usize = id.parse().map_err(|_| "invalid job ID")?;
                    let index = self
                        .jobs
                        .iter()
                        .position(|job| job.id == id)
                        .ok_or("unknown job ID")?;
                    self.last_status = self.jobs.remove(index).process.wait()?;
                } else {
                    let mut status = 0;
                    for mut job in self.jobs.drain(..) {
                        let code = job.process.wait()?;
                        if code != 0 {
                            status = code;
                        }
                    }
                    self.last_status = status;
                }
            }
            "help" => {
                println!("helloShell {}\nType commands for a grouped command guide. TUI: clear, banner, commands, tree. Files: pwd, ls, cat, mkdir, touch, cp, mv, rm, which. Scripts: let, fn, return, if, else, for, glob(), capture, try. Jobs: &, jobs, wait.\nUsage: hellosh [script.hsh] | -c 'command' | --check script.hsh | --complete 'prefix' | --check-config", env!("CARGO_PKG_VERSION"));
                self.last_status = 0;
            }
            _ => {
                if process::is_background(line, &self.vars)? {
                    if !self.allow_background {
                        return Err("background jobs are interactive only".into());
                    }
                    let process = process::start_background(line, &self.vars, &self.aliases)?;
                    self.next_job_id += 1;
                    let id = self.next_job_id;
                    self.jobs.push(JobEntry {
                        id,
                        command: line.into(),
                        process,
                    });
                    println!("[{id}] started");
                    self.last_status = 0;
                } else {
                    self.last_status = process::run(line, &self.vars, &self.aliases)?;
                }
            }
        }
        if try_command {
            self.vars
                .insert("status".into(), self.last_status.to_string());
        }
        Ok(true)
    }

    fn change_dir(&mut self, path: &std::path::Path) -> Result<(), String> {
        let old = env::current_dir().ok();
        env::set_current_dir(path).map_err(|e| format!("cd: {}: {e}", path.display()))?;
        self.previous_dir = old;
        self.last_status = 0;
        Ok(())
    }

    fn call_function(&mut self, name: &str, args: &[String]) -> Result<(bool, String), String> {
        let (params, body) = self
            .functions
            .get(name)
            .cloned()
            .ok_or_else(|| format!("unknown function: {name}"))?;
        if args.len() != params.len() {
            return Err(format!("{name} expects {} arguments", params.len()));
        }
        if self.call_depth >= 32 {
            return Err("function call limit reached".into());
        }
        let saved_vars = self.vars.clone();
        let saved_return = self.return_value.take();
        for (param, value) in params.iter().zip(args) {
            self.vars.insert(param.clone(), value.clone());
        }
        self.call_depth += 1;
        let result = self.run_statements(&body);
        self.call_depth -= 1;
        let value = self.return_value.take().unwrap_or_default();
        self.return_value = saved_return;
        self.vars = saved_vars;
        result.map(|continue_shell| (continue_shell, value))
    }
}

fn show_tree(path: &std::path::Path, prefix: &str, depth: usize) -> Result<(), String> {
    if depth > 8 {
        return Ok(());
    }
    let mut entries = fs::read_dir(path)
        .map_err(|e| format!("tree: {}: {e}", path.display()))?
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());
    for (index, entry) in entries.iter().take(200).enumerate() {
        let last = index + 1 == entries.len().min(200);
        let name = entry.file_name().to_string_lossy().into_owned();
        println!("{prefix}{}{}", if last { "└── " } else { "├── " }, name);
        if entry.path().is_dir() {
            show_tree(
                &entry.path(),
                &format!("{prefix}{}", if last { "    " } else { "│   " }),
                depth + 1,
            )?;
        }
    }
    if entries.len() > 200 {
        println!("{prefix}└── … ({} more entries)", entries.len() - 200);
    }
    Ok(())
}

fn find_paths(
    root: &std::path::Path,
    needle: &str,
    depth: usize,
    found: &mut Vec<std::path::PathBuf>,
) -> Result<(), String> {
    if depth > 16 || found.len() >= 5000 {
        return Ok(());
    }
    let entries = fs::read_dir(root).map_err(|e| format!("find: {}: {e}", root.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|name| name.to_lowercase().contains(needle))
        {
            found.push(path.clone());
        }
        if path.is_dir() {
            find_paths(&path, needle, depth + 1, found)?;
        }
        if found.len() >= 5000 {
            break;
        }
    }
    Ok(())
}

fn expand_home(value: &str) -> std::path::PathBuf {
    if value == "~" {
        return env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| value.into());
    }
    if let Some(rest) = value.strip_prefix("~/") {
        if let Some(home) = env::var_os("HOME") {
            return std::path::PathBuf::from(home).join(rest);
        }
    }
    value.into()
}

fn run_line(shell: &mut Shell, line: &str, number: usize) -> bool {
    match shell.execute(line) {
        Ok(keep_running) => keep_running,
        Err(error) => {
            eprintln!("hellosh:{number}: {error}");
            shell.last_status = 1;
            true
        }
    }
}

fn run_script(shell: &mut Shell, script: &str) {
    let result = parse_script(script).and_then(|statements| shell.run_statements(&statements));
    if let Err(error) = result {
        eprintln!("hellosh: {error}");
        if shell.last_status == 0 {
            shell.last_status = 1;
        }
    }
}

fn load_startup(shell: &mut Shell) {
    let mut paths = vec![std::path::PathBuf::from("/etc/helloshrc")];
    if let Some(home) = env::var_os("HOME") {
        paths.push(std::path::PathBuf::from(home).join(".helloshrc"));
    }
    for path in paths {
        if let Ok(script) = fs::read_to_string(&path) {
            run_script(shell, &script);
        }
    }
}

fn main() -> ExitCode {
    let mut shell = Shell::default();
    let args: Vec<String> = env::args().collect();
    if args.get(1).map(String::as_str) == Some("--complete") {
        for candidate in completion::candidates(args.get(2).map(String::as_str).unwrap_or("")) {
            println!("{candidate}");
        }
        return ExitCode::SUCCESS;
    }
    if args.get(1).map(String::as_str) == Some("--help") {
        println!("helloShell {} · Hello my Shell\nUsage: hellosh [script.hsh] | -c 'command' | --check script.hsh | --complete 'prefix' | --check-config | --version\nRun hellosh without arguments for the interactive shell.", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if args.get(1).map(String::as_str) == Some("--check") {
        let Some(path) = args.get(2) else {
            eprintln!("hellosh: --check needs a script path");
            return ExitCode::from(2);
        };
        return match fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|script| parse_script(&script).map(|_| ()))
        {
            Ok(()) => {
                println!("{path}: syntax OK");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("hellosh: {path}: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if args.get(1).map(String::as_str) == Some("--check-config") {
        return match appearance::Appearance::load() {
            Ok(_) => {
                println!("helloShell config OK");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("hellosh: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if args.get(1).map(String::as_str) == Some("--version") {
        println!("hellosh {}", env!("CARGO_PKG_VERSION"));
    } else if args.get(1).map(String::as_str) == Some("-c") {
        if let Some(command) = args.get(2) {
            run_line(&mut shell, command, 1);
        } else {
            eprintln!("hellosh: -c needs a command");
            shell.last_status = 2;
        }
    } else if let Some(path) = args.get(1) {
        match fs::read_to_string(path) {
            Ok(script) => run_script(&mut shell, &script),
            Err(error) => {
                eprintln!("hellosh: {path}: {error}");
                shell.last_status = 1;
            }
        }
    } else if io::stdin().is_terminal() {
        #[cfg(unix)]
        unsafe {
            libc::signal(libc::SIGINT, libc::SIG_IGN);
        }
        let appearance = match appearance::Appearance::load() {
            Ok(value) => value,
            Err(error) => {
                eprintln!("hellosh: {error}");
                appearance::Appearance::default()
            }
        };
        appearance.banner();
        shell.auto_cd = appearance.auto_cd;
        shell.allow_background = true;
        shell.history = history::History::load();
        load_startup(&mut shell);
        let mut duration = Duration::ZERO;
        loop {
            let prompt = appearance.prompt(shell.last_status, duration);
            let line = match editor::read_line(&prompt, &shell.history) {
                Ok(Some(line)) => line,
                Ok(None) => break,
                Err(_) => {
                    appearance::print_prompt(&appearance, shell.last_status, duration);
                    let mut line = String::new();
                    if io::stdin().read_line(&mut line).unwrap_or(0) == 0 {
                        break;
                    }
                    line
                }
            };
            shell.history.record(&line);
            let start = Instant::now();
            if !run_line(&mut shell, &line, 1) {
                break;
            }
            duration = start.elapsed();
        }
    } else {
        use std::io::Read;
        let mut script = String::new();
        if io::stdin().read_to_string(&mut script).is_err() {
            return ExitCode::FAILURE;
        }
        run_script(&mut shell, &script);
    }
    ExitCode::from(shell.last_status.clamp(0, 255) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_text_remains_one_argument() {
        let vars = HashMap::from([("input".into(), "a b; echo wrong *.rs".into())]);
        assert_eq!(
            words("run tool $input", &vars).unwrap(),
            ["run", "tool", "a b; echo wrong *.rs"]
        );
    }

    #[test]
    fn quoting_and_empty_arguments() {
        assert_eq!(
            words("tool 'a b' \"\"", &HashMap::new()).unwrap(),
            ["tool", "a b", ""]
        );
    }

    #[test]
    fn malformed_input_is_rejected() {
        assert!(words("tool 'unfinished", &HashMap::new()).is_err());
        assert!(words("tool ${unfinished", &HashMap::new()).is_err());
    }

    #[test]
    fn nested_blocks_and_conditions() {
        let script = "let project = helloShell\nif $project == helloShell {\nfor item in one two {\nlet result = $item\n}\n}\n";
        let statements = parse_script(script).unwrap();
        let mut shell = Shell::default();
        shell.run_statements(&statements).unwrap();
        assert_eq!(shell.vars.get("project").unwrap(), "helloShell");
        assert!(!shell.vars.contains_key("item"));
        assert_eq!(shell.vars.get("result").unwrap(), "two");
    }

    #[test]
    fn missing_block_close_is_error() {
        assert!(parse_script("if true {\nprint hi\n").is_err());
    }

    #[test]
    fn else_branch_runs_when_condition_is_false() {
        let script = "if one == two {\nlet result = wrong\n}\nelse {\nlet result = right\n}\n";
        let mut shell = Shell::default();
        shell
            .run_statements(&parse_script(script).unwrap())
            .unwrap();
        assert_eq!(shell.vars.get("result").unwrap(), "right");
    }

    #[test]
    fn script_stops_after_failed_command() {
        let script = "run false\nlet result = should_not_run\n";
        let mut shell = Shell::default();
        assert!(shell
            .run_statements(&parse_script(script).unwrap())
            .is_err());
        assert!(!shell.vars.contains_key("result"));
    }

    #[test]
    fn function_arguments_are_scoped_and_not_reparsed() {
        let script = "fn save(value) {\nlet result = $value\n}\nsave 'hello | cat'\n";
        let mut shell = Shell::default();
        shell
            .run_statements(&parse_script(script).unwrap())
            .unwrap();
        assert!(!shell.vars.contains_key("value"));
        assert!(!shell.vars.contains_key("result"));
    }

    #[test]
    fn try_keeps_failure_available_to_script() {
        let script = "try false\nif $status == 1 {\nlet result = handled\n}\n";
        let mut shell = Shell::default();
        shell
            .run_statements(&parse_script(script).unwrap())
            .unwrap();
        assert_eq!(shell.vars.get("result").unwrap(), "handled");
    }

    #[test]
    fn aliases_are_structured_arguments() {
        let mut shell = Shell::default();
        shell.execute("alias show = printf 'hello | cat'").unwrap();
        assert_eq!(shell.aliases["show"], ["printf", "hello | cat"]);
        assert!(shell.execute("alias print = printf bad").is_err());
    }

    #[test]
    fn captured_output_stays_one_variable_value() {
        let mut shell = Shell::default();
        shell
            .execute("capture message = printf 'hello | cat'")
            .unwrap();
        assert_eq!(shell.vars.get("message").unwrap(), "hello | cat");
        assert_eq!(
            words("print $message", &shell.vars).unwrap(),
            ["print", "hello | cat"]
        );
    }

    #[test]
    fn background_pipeline_can_be_waited_on() {
        let path = env::temp_dir().join(format!("hellosh-bg-{}", std::process::id()));
        let mut shell = Shell {
            allow_background: true,
            ..Shell::default()
        };
        shell
            .execute(&format!("printf hello | wc -c > '{}' &", path.display()))
            .unwrap();
        assert_eq!(shell.jobs.len(), 1);
        shell.execute("wait 1").unwrap();
        assert!(shell.jobs.is_empty());
        assert_eq!(shell.last_status, 0);
        assert_eq!(fs::read_to_string(&path).unwrap().trim(), "5");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn background_jobs_are_interactive_only() {
        assert!(Shell::default().execute("sleep 0 &").is_err());
    }

    #[test]
    fn explicit_glob_is_sorted_and_keeps_spaces_in_paths() {
        let dir = env::temp_dir().join(format!("hellosh-glob-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("b file.hsh"), "").unwrap();
        fs::write(dir.join("a.hsh"), "").unwrap();
        let expression = format!("glob('{}/*.hsh')", dir.display());
        let paths = loop_values(&expression, &HashMap::new()).unwrap();
        assert_eq!(
            paths,
            [
                dir.join("a.hsh").to_string_lossy(),
                dir.join("b file.hsh").to_string_lossy()
            ]
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ordinary_arguments_do_not_expand_globs() {
        assert_eq!(
            words("print *.hsh", &HashMap::new()).unwrap(),
            ["print", "*.hsh"]
        );
    }

    #[test]
    fn exit_accepts_explicit_status() {
        let mut shell = Shell::default();
        assert!(!shell.execute("exit 7").unwrap());
        assert_eq!(shell.last_status, 7);
        assert!(shell.execute("exit 256").is_err());
    }

    #[test]
    fn function_returns_one_safe_value() {
        let script = "fn identity(value) {\nreturn $value\nlet skipped = yes\n}\nlet answer = identity(\"a b | cat\")\n";
        let mut shell = Shell::default();
        shell
            .run_statements(&parse_script(script).unwrap())
            .unwrap();
        assert_eq!(shell.vars.get("answer").unwrap(), "a b | cat");
        assert!(!shell.vars.contains_key("skipped"));
        assert_eq!(
            words("print $answer", &shell.vars).unwrap(),
            ["print", "a b | cat"]
        );
    }

    #[test]
    fn return_exits_nested_loop_and_can_call_another_function() {
        let script = "fn first(value) {\nfor item in one two {\nreturn $item\n}\n}\nfn outer(value) {\nlet inner = first($value)\nreturn $inner\n}\nlet answer = outer(ignored)\n";
        let mut shell = Shell::default();
        shell
            .run_statements(&parse_script(script).unwrap())
            .unwrap();
        assert_eq!(shell.vars.get("answer").unwrap(), "one");
        assert!(!shell.vars.contains_key("item"));
        assert!(!shell.vars.contains_key("inner"));
    }

    #[test]
    fn return_outside_function_is_an_error() {
        assert!(Shell::default().execute("return nope").is_err());
    }

    #[test]
    fn direct_function_call_and_exit_propagation_work() {
        let script = "fn stop(value) {\nexit 9\n}\nstop(ignored)\nlet skipped = yes\n";
        let mut shell = Shell::default();
        assert!(!shell
            .run_statements(&parse_script(script).unwrap())
            .unwrap());
        assert_eq!(shell.last_status, 9);
        assert!(!shell.vars.contains_key("skipped"));
    }

    #[test]
    fn recursive_function_calls_have_a_limit() {
        let script = "fn again() {\nagain()\n}\nagain()\n";
        let mut shell = Shell::default();
        assert!(shell
            .run_statements(&parse_script(script).unwrap())
            .unwrap_err()
            .contains("function call limit"));
    }
}
