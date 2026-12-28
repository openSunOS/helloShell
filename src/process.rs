use std::collections::HashMap;
use std::env;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::process::{Child, Command, Stdio};

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Word(String),
    Pipe,
    Input,
    Output,
    Append,
    Background,
}

fn tokenize(line: &str, vars: &HashMap<String, String>) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut active = false;
    let mut quote = None;
    let mut chars = line.chars().peekable();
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
                    tokens.push(Token::Word(std::mem::take(&mut word)));
                    active = false;
                }
            }
            '|' | '<' | '>' | '&' if quote.is_none() => {
                if active {
                    tokens.push(Token::Word(std::mem::take(&mut word)));
                    active = false;
                }
                tokens.push(match ch {
                    '|' => Token::Pipe,
                    '<' => Token::Input,
                    '&' => Token::Background,
                    _ if chars.peek() == Some(&'>') => {
                        chars.next();
                        Token::Append
                    }
                    _ => Token::Output,
                });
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
        tokens.push(Token::Word(word));
    }
    Ok(tokens)
}

#[derive(Debug, Default)]
struct Stage {
    args: Vec<String>,
    input: Option<String>,
    output: Option<(String, bool)>,
}

fn parse_pipeline(tokens: Vec<Token>) -> Result<Vec<Stage>, String> {
    let mut stages = vec![Stage::default()];
    let mut iter = tokens.into_iter();
    while let Some(token) = iter.next() {
        let stage = stages.last_mut().unwrap();
        match token {
            Token::Word(value) => stage.args.push(value),
            Token::Pipe => {
                if stage.args.is_empty() {
                    return Err("missing command before |".into());
                }
                if stage.output.is_some() {
                    return Err("output redirection before | is unsupported".into());
                }
                stages.push(Stage::default());
            }
            Token::Input | Token::Output | Token::Append => {
                let Some(Token::Word(path)) = iter.next() else {
                    return Err("redirection needs a filename".into());
                };
                match token {
                    Token::Input => {
                        if stage.input.replace(path).is_some() {
                            return Err("duplicate input redirection".into());
                        }
                    }
                    Token::Output | Token::Append => {
                        if stage
                            .output
                            .replace((path, token == Token::Append))
                            .is_some()
                        {
                            return Err("duplicate output redirection".into());
                        }
                    }
                    _ => unreachable!(),
                }
            }
            Token::Background => {
                return Err("& is only allowed at the end of an interactive command".into())
            }
        }
    }
    if stages.iter().any(|s| s.args.is_empty()) {
        return Err("missing command in pipeline".into());
    }
    if stages.iter().skip(1).any(|s| s.input.is_some()) {
        return Err("input redirection must be on the first command".into());
    }
    Ok(stages)
}

fn prepared_stages(
    line: &str,
    vars: &HashMap<String, String>,
    aliases: &HashMap<String, Vec<String>>,
) -> Result<Vec<Stage>, String> {
    prepared_stages_tokens(tokenize(line, vars)?, aliases)
}

fn prepared_stages_tokens(
    tokens: Vec<Token>,
    aliases: &HashMap<String, Vec<String>>,
) -> Result<Vec<Stage>, String> {
    let mut stages = parse_pipeline(tokens)?;
    for stage in &mut stages {
        if let Some(expansion) = aliases.get(&stage.args[0]) {
            let mut args = expansion.clone();
            args.extend(stage.args.drain(1..));
            stage.args = args;
        }
    }
    Ok(stages)
}

pub fn is_background(line: &str, vars: &HashMap<String, String>) -> Result<bool, String> {
    let tokens = tokenize(line, vars)?;
    Ok(tokens.last() == Some(&Token::Background))
}

pub struct BackgroundJob {
    children: Vec<Option<Child>>,
    status: i32,
}

impl BackgroundJob {
    pub fn poll(&mut self) -> Result<Option<i32>, String> {
        for child in &mut self.children {
            if let Some(running) = child {
                if let Some(status) = running.try_wait().map_err(|e| e.to_string())? {
                    if !status.success() {
                        self.status = status.code().unwrap_or(128);
                    }
                    *child = None;
                }
            }
        }
        Ok(if self.children.iter().all(Option::is_none) {
            Some(self.status)
        } else {
            None
        })
    }

    pub fn wait(&mut self) -> Result<i32, String> {
        for child in &mut self.children {
            if let Some(mut running) = child.take() {
                let status = running.wait().map_err(|e| e.to_string())?;
                if !status.success() {
                    self.status = status.code().unwrap_or(128);
                }
            }
        }
        Ok(self.status)
    }
}

pub fn start_background(
    line: &str,
    vars: &HashMap<String, String>,
    aliases: &HashMap<String, Vec<String>>,
) -> Result<BackgroundJob, String> {
    let mut tokens = tokenize(line, vars)?;
    if tokens.pop() != Some(Token::Background) {
        return Err("missing background operator".into());
    }
    let stages = prepared_stages_tokens(tokens, aliases)?;
    let count = stages.len();
    let mut children = Vec::new();
    let mut previous = None;
    #[cfg(unix)]
    let mut group: Option<libc::pid_t> = None;
    for (index, stage) in stages.into_iter().enumerate() {
        let mut command = Command::new(&stage.args[0]);
        command.args(&stage.args[1..]);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            let target_group = group.unwrap_or(0);
            unsafe {
                command.pre_exec(move || {
                    if libc::setpgid(0, target_group) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    libc::signal(libc::SIGINT, libc::SIG_DFL);
                    Ok(())
                });
            }
        }
        if let Some(path) = stage.input {
            command.stdin(File::open(&path).map_err(|e| format!("{path}: {e}"))?);
        } else if let Some(stdout) = previous.take() {
            command.stdin(stdout);
        } else {
            command.stdin(Stdio::null());
        }
        if let Some((path, append)) = stage.output {
            let file = OpenOptions::new()
                .write(true)
                .create(true)
                .append(append)
                .truncate(!append)
                .open(&path)
                .map_err(|e| format!("{path}: {e}"))?;
            command.stdout(Stdio::from(file));
        } else if index + 1 < count {
            command.stdout(Stdio::piped());
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("{}: {e}", stage.args[0]))?;
        #[cfg(unix)]
        if group.is_none() {
            group = Some(child.id() as libc::pid_t);
        }
        previous = child.stdout.take();
        children.push(Some(child));
    }
    Ok(BackgroundJob {
        children,
        status: 0,
    })
}

fn execute_pipeline(
    line: &str,
    vars: &HashMap<String, String>,
    aliases: &HashMap<String, Vec<String>>,
    capture: bool,
) -> Result<(i32, Option<String>), String> {
    let stages = prepared_stages(line, vars, aliases)?;
    let count = stages.len();
    if capture && stages.last().is_some_and(|stage| stage.output.is_some()) {
        return Err("capture cannot also redirect stdout".into());
    }
    let mut children: Vec<Child> = Vec::new();
    let mut previous = None;
    let mut reader: Option<std::thread::JoinHandle<Result<String, String>>> = None;
    for (index, stage) in stages.into_iter().enumerate() {
        let mut command = Command::new(&stage.args[0]);
        command.args(&stage.args[1..]);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            unsafe {
                command.pre_exec(|| {
                    libc::signal(libc::SIGINT, libc::SIG_DFL);
                    Ok(())
                });
            }
        }
        if let Some(path) = stage.input {
            command.stdin(File::open(&path).map_err(|e| format!("{path}: {e}"))?);
        } else if let Some(stdout) = previous.take() {
            command.stdin(stdout);
        }
        if let Some((path, append)) = stage.output {
            let file = OpenOptions::new()
                .write(true)
                .create(true)
                .append(append)
                .truncate(!append)
                .open(&path)
                .map_err(|e| format!("{path}: {e}"))?;
            command.stdout(Stdio::from(file));
        } else if index + 1 < count || capture {
            command.stdout(Stdio::piped());
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("{}: {e}", stage.args[0]))?;
        if index + 1 == count && capture {
            let mut stdout = child.stdout.take().ok_or("capture stream unavailable")?;
            reader = Some(std::thread::spawn(move || {
                let mut output = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    let count = stdout.read(&mut chunk).map_err(|e| e.to_string())?;
                    if count == 0 {
                        break;
                    }
                    if output.len() <= 1024 * 1024 {
                        let keep = (1024 * 1024 + 1 - output.len()).min(count);
                        output.extend_from_slice(&chunk[..keep]);
                    }
                }
                if output.len() > 1024 * 1024 {
                    return Err("captured output exceeds 1 MiB".into());
                }
                String::from_utf8(output).map_err(|_| "captured output is not UTF-8".into())
            }));
        } else {
            previous = child.stdout.take();
        }
        children.push(child);
    }
    let mut code = 0;
    for mut child in children {
        let status = child.wait().map_err(|e| e.to_string())?;
        if !status.success() {
            code = status.code().unwrap_or(128);
        }
    }
    let output = match reader {
        Some(reader) => Some(reader.join().map_err(|_| "capture reader failed")??),
        None => None,
    };
    Ok((code, output))
}

pub fn run(
    line: &str,
    vars: &HashMap<String, String>,
    aliases: &HashMap<String, Vec<String>>,
) -> Result<i32, String> {
    execute_pipeline(line, vars, aliases, false).map(|(code, _)| code)
}

pub fn capture(
    line: &str,
    vars: &HashMap<String, String>,
    aliases: &HashMap<String, Vec<String>>,
) -> Result<(i32, String), String> {
    execute_pipeline(line, vars, aliases, true).map(|(code, output)| {
        (
            code,
            output.unwrap_or_default().trim_end_matches('\n').to_owned(),
        )
    })
}

pub fn has_operator(line: &str, vars: &HashMap<String, String>) -> Result<bool, String> {
    Ok(tokenize(line, vars)?
        .iter()
        .any(|token| !matches!(token, Token::Word(_))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variable_cannot_create_pipeline_or_redirection() {
        let vars = HashMap::from([("input".into(), "text | cat > file".into())]);
        assert_eq!(
            tokenize("echo $input", &vars).unwrap(),
            [
                Token::Word("echo".into()),
                Token::Word("text | cat > file".into())
            ]
        );
    }

    #[test]
    fn quoted_operators_are_literals() {
        assert_eq!(
            tokenize("echo '|' \"a>b\"", &HashMap::new()).unwrap(),
            [
                Token::Word("echo".into()),
                Token::Word("|".into()),
                Token::Word("a>b".into())
            ]
        );
    }

    #[test]
    fn background_operator_cannot_come_from_variable() {
        let vars = HashMap::from([("literal".into(), "&".into())]);
        assert!(!is_background("printf $literal", &vars).unwrap());
        assert!(!is_background("printf '&'", &vars).unwrap());
        assert!(is_background("sleep 1 &", &vars).unwrap());
        assert!(parse_pipeline(tokenize("echo hi & later", &vars).unwrap()).is_err());
    }

    #[test]
    fn invalid_pipeline_is_rejected() {
        assert!(parse_pipeline(tokenize("echo hi |", &HashMap::new()).unwrap()).is_err());
        assert!(parse_pipeline(tokenize("echo hi >", &HashMap::new()).unwrap()).is_err());
    }

    #[test]
    fn pipeline_and_redirection_work_together() {
        let path = std::env::temp_dir().join(format!("hellosh-pipe-{}", std::process::id()));
        let command = format!("printf hello | wc -c > '{}'", path.display());
        assert_eq!(run(&command, &HashMap::new(), &HashMap::new()).unwrap(), 0);
        assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), "5");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn alias_expansion_cannot_create_operators() {
        let aliases =
            HashMap::from([("show".into(), vec!["printf".into(), "literal | cat".into()])]);
        let path = std::env::temp_dir().join(format!("hellosh-alias-{}", std::process::id()));
        let command = format!("show > '{}'", path.display());
        assert_eq!(run(&command, &HashMap::new(), &aliases).unwrap(), 0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "literal | cat");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn captures_pipeline_output() {
        let (status, output) =
            capture("printf hello | wc -c", &HashMap::new(), &HashMap::new()).unwrap();
        assert_eq!(status, 0);
        assert_eq!(output.trim(), "5");
    }

    #[test]
    fn capture_rejects_oversized_output() {
        let path = std::env::temp_dir().join(format!("hellosh-large-{}", std::process::id()));
        std::fs::write(&path, vec![b'x'; 1024 * 1024 + 1]).unwrap();
        let result = capture(
            &format!("cat '{}'", path.display()),
            &HashMap::new(),
            &HashMap::new(),
        );
        std::fs::remove_file(path).unwrap();
        assert!(result.unwrap_err().contains("exceeds 1 MiB"));
    }
}
