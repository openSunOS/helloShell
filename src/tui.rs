use std::io::{self, IsTerminal, Write};

pub fn color_enabled(setting: &str) -> bool {
    setting == "always"
        || (setting == "auto"
            && io::stdout().is_terminal()
            && std::env::var_os("NO_COLOR").is_none())
}

pub fn paint(text: &str, style: &str, enabled: bool) -> String {
    if enabled {
        format!("\x1b[{style}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

pub fn ribbon(text: &str, foreground: u8, background: u8, enabled: bool, first: bool) -> String {
    if !enabled {
        return format!("{} {text} ", if first { "" } else { "·" });
    }
    format!(
        "\x1b[38;5;{foreground};48;5;{background}m{} {text} \x1b[0m",
        if first { "" } else { "" }
    )
}

pub fn clear() {
    print!("\x1b[2J\x1b[H");
    let _ = io::stdout().flush();
}

pub fn page(title: &str, lines: &[String]) {
    let enabled = io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    let width = std::env::var("COLUMNS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(80)
        .clamp(30, 240);
    let rule = "─".repeat(width);
    println!("{}", paint(&rule, "38;5;45", enabled));
    println!("{}", paint(title, "1;38;5;213", enabled));
    println!("{}", paint(&rule, "38;5;45", enabled));
    for line in lines {
        println!("  {line}");
    }
    println!("{}", paint(&rule, "38;5;45", enabled));
}
