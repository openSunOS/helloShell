use std::collections::HashMap;
use std::env;
use std::fs::{File, OpenOptions};
use std::process::{Child, Command, Stdio};

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Word(String),
    Pipe,
    Input,
    Output,
    Append,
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
            '|' | '<' | '>' if quote.is_none() => {
                if active {
                    tokens.push(Token::Word(std::mem::take(&mut word)));
                    active = false;
                }
                tokens.push(match ch {
                    '|' => Token::Pipe,
                    '<' => Token::Input,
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

pub fn run(line: &str, vars: &HashMap<String, String>) -> Result<i32, String> {
    let stages = parse_pipeline(tokenize(line, vars)?)?;
    let count = stages.len();
    let mut children: Vec<Child> = Vec::new();
    let mut previous = None;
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
        } else if index + 1 < count {
            command.stdout(Stdio::piped());
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("{}: {e}", stage.args[0]))?;
        previous = child.stdout.take();
        children.push(child);
    }
    let mut code = 0;
    for mut child in children {
        let status = child.wait().map_err(|e| e.to_string())?;
        if !status.success() {
            code = status.code().unwrap_or(128);
        }
    }
    Ok(code)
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
    fn invalid_pipeline_is_rejected() {
        assert!(parse_pipeline(tokenize("echo hi |", &HashMap::new()).unwrap()).is_err());
        assert!(parse_pipeline(tokenize("echo hi >", &HashMap::new()).unwrap()).is_err());
    }

    #[test]
    fn pipeline_and_redirection_work_together() {
        let path = std::env::temp_dir().join(format!("hellosh-pipe-{}", std::process::id()));
        let command = format!("printf hello | wc -c > '{}'", path.display());
        assert_eq!(run(&command, &HashMap::new()).unwrap(), 0);
        assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), "5");
        std::fs::remove_file(path).unwrap();
    }
}
