use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::process::{Command, ExitCode};

#[derive(Default)]
struct Shell {
    vars: HashMap<String, String>,
    last_status: i32,
}

fn words(line: &str, vars: &HashMap<String, String>) -> Result<Vec<String>, String> {
    let mut result = Vec::new();
    let mut word = String::new();
    let mut active = false;
    let mut chars = line.chars().peekable();
    let mut quote = None;
    while let Some(ch) = chars.next() {
        match ch {
            '\'' | '"' if quote == Some(ch) => quote = None,
            '\'' | '"' if quote.is_none() => {
                quote = Some(ch);
                active = true;
            }
            '\\' if quote != Some('\'') => {
                word.push(chars.next().ok_or("trailing escape")?);
                active = true;
            }
            '$' if quote != Some('\'') => {
                let mut name = String::new();
                if chars.peek() == Some(&'{') {
                    chars.next();
                    while let Some(&c) = chars.peek() {
                        if c == '}' {
                            break;
                        }
                        name.push(c);
                        chars.next();
                    }
                    if chars.next() != Some('}') {
                        return Err("missing } in variable".into());
                    }
                } else {
                    while let Some(&c) = chars.peek() {
                        if c.is_ascii_alphanumeric() || c == '_' {
                            name.push(c);
                            chars.next();
                        } else {
                            break;
                        }
                    }
                }
                if name.is_empty() {
                    word.push('$');
                } else if let Some(value) = vars.get(&name) {
                    word.push_str(value);
                } else if let Ok(value) = env::var(&name) {
                    word.push_str(&value);
                }
                active = true;
            }
            c if c.is_whitespace() && quote.is_none() => {
                if active {
                    result.push(std::mem::take(&mut word));
                    active = false;
                }
            }
            c => {
                word.push(c);
                active = true;
            }
        }
    }
    if quote.is_some() {
        return Err("unclosed quote".into());
    }
    if active {
        result.push(word);
    }
    Ok(result)
}

impl Shell {
    fn execute(&mut self, line: &str) -> Result<bool, String> {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return Ok(true);
        }
        let line = line.strip_prefix("run ").unwrap_or(line);
        if let Some(rest) = line.strip_prefix("let ") {
            let (name, value) = rest.split_once('=').ok_or("expected: let name = value")?;
            let name = name.trim();
            if !valid_name(name) {
                return Err(format!("invalid variable name: {name}"));
            }
            let values = words(value.trim(), &self.vars)?;
            if values.len() != 1 {
                return Err("variable value must be one quoted or unquoted word".into());
            }
            self.vars.insert(name.to_owned(), values[0].clone());
            self.last_status = 0;
            return Ok(true);
        }
        let args = words(line, &self.vars)?;
        if args.is_empty() {
            return Ok(true);
        }
        match args[0].as_str() {
            "exit" => return Ok(false),
            "cd" => {
                if args.len() > 2 {
                    return Err("cd accepts one path".into());
                }
                let path = args
                    .get(1)
                    .cloned()
                    .or_else(|| env::var("HOME").ok())
                    .ok_or("HOME is unset")?;
                env::set_current_dir(&path).map_err(|e| format!("cd: {e}"))?;
                self.last_status = 0;
            }
            "print" => {
                println!("{}", args[1..].join(" "));
                self.last_status = 0;
            }
            "help" => {
                println!("helloShell 0.1\nCommands: cd, print, let, run, exit\nUsage: hellosh [script.hsh] | -c 'command'\nArguments are never reparsed as shell code.");
                self.last_status = 0;
            }
            _ => {
                let status = Command::new(&args[0])
                    .args(&args[1..])
                    .status()
                    .map_err(|e| format!("{}: {e}", args[0]))?;
                self.last_status = status.code().unwrap_or(128);
            }
        }
        Ok(true)
    }
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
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

fn main() -> ExitCode {
    let mut shell = Shell::default();
    let args: Vec<String> = env::args().collect();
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
            Ok(script) => {
                for (i, line) in script.lines().enumerate() {
                    if !run_line(&mut shell, line, i + 1) {
                        break;
                    }
                }
            }
            Err(error) => {
                eprintln!("hellosh: {path}: {error}");
                shell.last_status = 1;
            }
        }
    } else if io::stdin().is_terminal() {
        println!(
            "helloShell {} · {}",
            env!("CARGO_PKG_VERSION"),
            env::consts::OS
        );
        let stdin = io::stdin();
        let mut line = String::new();
        loop {
            let cwd = env::current_dir().unwrap_or_default();
            print!("{} ❯ ", cwd.display());
            if io::stdout().flush().is_err() {
                break;
            }
            line.clear();
            if stdin.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            if !run_line(&mut shell, &line, 1) {
                break;
            }
        }
    } else {
        use std::io::Read;
        let mut script = String::new();
        if io::stdin().read_to_string(&mut script).is_err() {
            return ExitCode::FAILURE;
        }
        for (i, line) in script.lines().enumerate() {
            if !run_line(&mut shell, line, i + 1) {
                break;
            }
        }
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
}
