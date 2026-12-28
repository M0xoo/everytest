//! Texts of a flow, which can have expressions in them: `Hello ${NAME}`.

use serde_json::Value;

/// A part of a text.
#[derive(Debug, PartialEq)]
pub enum Part<'t> {
    Plain(&'t str),
    Script(&'t str),
}

/// Takes a text apart. An expression has no `$` in it and ends with the last `}` before the next one.
pub fn parts(text: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut rest = text;
    let mut from = 0;
    while let Some(found) = rest[from..].find("${") {
        let start = from + found;
        let inner = &rest[start + 2..];
        let limit = inner.find('$').unwrap_or(inner.len());
        let end = inner[..limit].rfind('}');
        match end {
            // A backslash in front takes the meaning away, and goes away itself.
            Some(end) if rest[..start].ends_with('\\') => {
                parts.push(Part::Plain(&rest[..start - 1]));
                let after = start + 2 + end + 1;
                parts.push(Part::Plain(&rest[start..after]));
                rest = &rest[after..];
                from = 0;
            }
            Some(end) => {
                parts.push(Part::Plain(&rest[..start]));
                parts.push(Part::Script(&inner[..end]));
                rest = &inner[end + 1..];
                from = 0;
            }
            None => from = start + 2,
        }
    }
    parts.push(Part::Plain(rest));
    parts.retain(|part| *part != Part::Plain(""));
    parts
}

/// The text as an expression in JavaScript.
pub fn expression(text: &str) -> String {
    let parts = parts(text);
    if parts.iter().all(|part| matches!(part, Part::Plain(_))) {
        let plain: String = parts.iter().map(|part| if let Part::Plain(text) = part { text } else { "" }).collect();
        return quoted(&plain);
    }
    let parts = parts.iter().map(|part| match part {
        Part::Plain(text) => text.replace('\\', "\\\\").replace('`', "\\`").replace("${", "\\${"),
        Part::Script(script) => match script.trim().trim_end_matches(';') {
            "" => String::new(),
            script => format!("${{({script})}}"),
        },
    });
    format!("`{}`", parts.collect::<String>())
}

/// The scripts in a text, to run them one after the other.
pub fn scripts(text: &str) -> impl Iterator<Item = &str> {
    parts(text).into_iter().filter_map(|part| if let Part::Script(script) = part { Some(script) } else { None })
}

pub fn quoted(text: &str) -> String {
    Value::from(text).to_string()
}

/// Whether a name can be one in JavaScript.
pub fn is_identifier(name: &str) -> bool {
    let is_part = |letter: char| letter.is_alphanumeric() || letter == '_' || letter == '$';
    name.chars().all(is_part) && name.chars().next().is_some_and(|first| !first.is_ascii_digit())
}
