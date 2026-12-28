use std::collections::HashMap;
use std::env;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Token {
    Word(String),
    Pipe,
    Input,
    Output,
    Append,
    Background,
}

pub(crate) fn tokenize(line: &str, vars: &HashMap<String, String>) -> Result<Vec<Token>, String> {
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
            '~' if quote.is_none()
                && !active
                && chars
                    .peek()
                    .is_none_or(|next| *next == '/' || next.is_whitespace()) =>
            {
                word.push_str(&env::var("HOME").unwrap_or_else(|_| "~".into()));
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

#[derive(Clone, Debug)]
pub enum Statement {
    Command(usize, String),
    If(usize, String, Vec<Statement>, Vec<Statement>),
    For(usize, String, String, Vec<Statement>),
    Function(String, Vec<String>, Vec<Statement>),
}

fn parse_block(
    lines: &[(usize, String)],
    cursor: &mut usize,
    nested: bool,
) -> Result<Vec<Statement>, String> {
    let mut statements = Vec::new();
    while *cursor < lines.len() {
        let (number, raw) = &lines[*cursor];
        let line = raw.trim();
        *cursor += 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "}" {
            if nested {
                return Ok(statements);
            } else {
                return Err(format!("line {number}: unexpected }}"));
            }
        }
        if let Some(condition) = line.strip_prefix("if ").and_then(|s| s.strip_suffix('{')) {
            let then_body = parse_block(lines, cursor, true)?;
            let mut else_body = Vec::new();
            let mut lookahead = *cursor;
            while lookahead < lines.len()
                && (lines[lookahead].1.trim().is_empty()
                    || lines[lookahead].1.trim().starts_with('#'))
            {
                lookahead += 1;
            }
            if lookahead < lines.len() && lines[lookahead].1.trim() == "else {" {
                *cursor = lookahead + 1;
                else_body = parse_block(lines, cursor, true)?;
            }
            statements.push(Statement::If(
                *number,
                condition.trim().into(),
                then_body,
                else_body,
            ));
        } else if let Some(header) = line.strip_prefix("for ").and_then(|s| s.strip_suffix('{')) {
            let (name, values) = header
                .trim()
                .split_once(" in ")
                .ok_or_else(|| format!("line {number}: expected: for name in values {{"))?;
            if !valid_name(name.trim()) {
                return Err(format!("line {number}: invalid loop variable"));
            }
            let body = parse_block(lines, cursor, true)?;
            statements.push(Statement::For(
                *number,
                name.trim().into(),
                values.trim().into(),
                body,
            ));
        } else if let Some(header) = line.strip_prefix("fn ").and_then(|s| s.strip_suffix('{')) {
            let (name, params) = header
                .trim()
                .split_once('(')
                .ok_or_else(|| format!("line {number}: expected: fn name(args) {{"))?;
            let params = params
                .trim()
                .strip_suffix(')')
                .ok_or_else(|| format!("line {number}: missing )"))?;
            if !valid_name(name.trim()) {
                return Err(format!("line {number}: invalid function name"));
            }
            let mut names = Vec::new();
            for part in params.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if !valid_name(part) || names.contains(&part.to_string()) {
                    return Err(format!("line {number}: invalid or duplicate parameter"));
                }
                names.push(part.to_owned());
            }
            let body = parse_block(lines, cursor, true)?;
            statements.push(Statement::Function(name.trim().into(), names, body));
        } else if line == "else {" {
            return Err(format!("line {number}: else without if"));
        } else {
            statements.push(Statement::Command(*number, line.into()));
        }
    }
    if nested {
        Err("missing } at end of block".into())
    } else {
        Ok(statements)
    }
}

pub fn parse_script(script: &str) -> Result<Vec<Statement>, String> {
    let lines: Vec<_> = script
        .lines()
        .enumerate()
        .flat_map(|(i, s)| {
            if s.trim() == "} else {" {
                vec![(i + 1, "}".into()), (i + 1, "else {".into())]
            } else {
                vec![(i + 1, s.to_owned())]
            }
        })
        .collect();
    parse_block(&lines, &mut 0, false)
}

pub fn words(line: &str, vars: &HashMap<String, String>) -> Result<Vec<String>, String> {
    tokenize(line, vars)?
        .into_iter()
        .map(|token| match token {
            Token::Word(value) => Ok(value),
            Token::Pipe => Ok("|".into()),
            Token::Input => Ok("<".into()),
            Token::Output => Ok(">".into()),
            Token::Append => Ok(">>".into()),
            Token::Background => Ok("&".into()),
        })
        .collect()
}

pub fn call_expression(
    expression: &str,
    vars: &HashMap<String, String>,
) -> Result<Option<(String, Vec<String>)>, String> {
    let expression = expression.trim();
    if expression.starts_with(['\'', '"']) {
        return Ok(None);
    }
    let Some((name, rest)) = expression.split_once('(') else {
        return Ok(None);
    };
    if !valid_name(name.trim()) {
        return Ok(None);
    }
    if !expression.ends_with(')') {
        return Err("missing ) in function call".into());
    }
    let arguments = &rest[..rest.len() - 1];
    if arguments.trim().is_empty() {
        return Ok(Some((name.trim().into(), Vec::new())));
    }
    let mut parts = Vec::new();
    let mut quote = None;
    let mut escaped = false;
    let mut start = 0;
    for (index, ch) in arguments.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            continue;
        }
        if quote == Some(ch) {
            quote = None;
            continue;
        }
        if quote.is_none() && matches!(ch, '\'' | '"') {
            quote = Some(ch);
            continue;
        }
        if quote.is_none() && ch == ',' {
            parts.push(&arguments[start..index]);
            start = index + ch.len_utf8();
        }
    }
    if quote.is_some() {
        return Err("unclosed quote in function call".into());
    }
    parts.push(&arguments[start..]);
    let mut values = Vec::new();
    for part in parts {
        let words = words(part.trim(), vars)?;
        if words.len() != 1 {
            return Err("each function argument must be one value".into());
        }
        values.push(words[0].clone());
    }
    Ok(Some((name.trim().into(), values)))
}

pub fn loop_values(
    expression: &str,
    vars: &HashMap<String, String>,
) -> Result<Vec<String>, String> {
    let expression = expression.trim();
    if let Some(pattern) = expression
        .strip_prefix("glob(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let values = words(pattern.trim(), vars)?;
        if values.len() != 1 {
            return Err("glob() needs one pattern".into());
        }
        let options = glob::MatchOptions {
            case_sensitive: true,
            require_literal_separator: false,
            require_literal_leading_dot: true,
        };
        let mut paths = Vec::new();
        for item in glob::glob_with(&values[0], options).map_err(|e| e.to_string())? {
            let path = item.map_err(|e| e.to_string())?;
            let value = path
                .into_os_string()
                .into_string()
                .map_err(|_| "glob() matched a non-UTF-8 path")?;
            paths.push(value);
            if paths.len() > 10_000 {
                return Err("glob() matched more than 10000 paths".into());
            }
        }
        paths.sort();
        Ok(paths)
    } else {
        words(expression, vars)
    }
}

pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn function_call_arguments_keep_quotes_and_commas() {
        let vars = HashMap::from([("name".into(), "a | b".into())]);
        assert_eq!(
            call_expression("join(\"hello, world\", $name)", &vars).unwrap(),
            Some(("join".into(), vec!["hello, world".into(), "a | b".into()]))
        );
        assert_eq!(call_expression("\"literal(x)\"", &vars).unwrap(), None);
    }

    #[test]
    fn function_call_rejects_multiple_words_per_argument() {
        assert!(call_expression("join(a b)", &HashMap::new()).is_err());
    }

    #[test]
    fn malformed_function_call_is_an_error() {
        assert!(call_expression("join(a", &HashMap::new()).is_err());
    }

    #[test]
    fn unquoted_tilde_expands_without_reparsing() {
        let home = env::var("HOME").unwrap();
        assert_eq!(
            words("print ~/file", &HashMap::new()).unwrap(),
            ["print", &format!("{home}/file")]
        );
        assert_eq!(
            words("print '~/file'", &HashMap::new()).unwrap(),
            ["print", "~/file"]
        );
    }

    #[test]
    fn else_can_follow_blank_and_comment_lines() {
        let script = "if false {\nprint wrong\n}\n\n# explanation\nelse {\nprint right\n}\n";
        assert!(parse_script(script).is_ok());
    }

    #[test]
    fn else_can_share_a_line_with_closing_brace() {
        let script = "if false {\nprint wrong\n} else {\nprint right\n}\n";
        assert!(parse_script(script).is_ok());
    }
}
