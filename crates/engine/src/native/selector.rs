//! What tests write to say which elements they mean.

use std::rc::Rc;

use serde_json::json;

use super::{
    World,
    browser::Locator,
    value::{Fields, Flow, Stop, Value},
};

/// One part of a target, as the browser plugin takes it.
pub type Part = serde_json::Value;

/// A glob as the source of a regular expression.
pub fn glob(glob: &str) -> String {
    let mut out = String::new();
    let mut rest = glob;
    let mut closing: Vec<char> = Vec::new();
    while let Some(character) = rest.chars().next() {
        let mut length = character.len_utf8();
        match character {
            '*' if rest.starts_with("**/") => {
                out.push_str("(?:.*/)?");
                length = 3;
            }
            '*' if rest.starts_with("**") => {
                out.push_str(".*");
                length = 2;
            }
            '*' => out.push_str("[^/]*"),
            '{' if rest.contains('}') => {
                out.push_str("(?:");
                closing.push('}');
            }
            '@' | '+' if rest[1..].starts_with('(') && rest.contains(')') => {
                out.push_str("(?:");
                closing.push(')');
                length = 2;
            }
            ',' if closing.last() == Some(&'}') => out.push('|'),
            '|' if closing.last() == Some(&')') => out.push('|'),
            other if closing.last() == Some(&other) => {
                out.push(')');
                closing.pop();
            }
            '.' | '+' | '?' | '^' | '$' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '\\' => {
                out.push('\\');
                out.push(character);
            }
            other => out.push(other),
        }
        rest = &rest[length..];
    }
    out
}

fn css(value: &str) -> Part {
    json!({ "kind": "css", "value": value })
}

fn unquoted(text: &str) -> Option<&str> {
    ['"', '\''].iter().find_map(|quote| text.strip_prefix(*quote)?.strip_suffix(*quote))
}

fn engine(name: &str, value: &str) -> Flow<Vec<Part>> {
    Ok(vec![match name {
        "css" => return parse_css(value),
        "xpath" => json!({ "kind": "xpath", "value": value }),
        "text" => {
            let regex = value.strip_prefix('/').and_then(|rest| rest.rsplit_once('/'));
            match (regex.filter(|(_, flags)| flags.chars().all(|flag| flag.is_ascii_lowercase())), unquoted(value)) {
                (Some((regex, flags)), _) => json!({ "kind": "text", "value": { "regex": regex, "flags": flags } }),
                (None, Some(exact)) => json!({ "kind": "text", "value": exact, "exact": true }),
                (None, None) => json!({ "kind": "text", "value": value }),
            }
        }
        "id" | "data-testid" => json!({ "kind": "attribute", "name": name, "value": value, "exact": true }),
        "nth" => json!({ "kind": "nth", "index": value.parse::<i64>().unwrap_or(0) }),
        "visible" => json!({ "kind": "filter", "visible": value == "true" }),
        _ => return Err(Stop::gap(format_args!("the selector engine \"{name}\""))),
    }])
}

/// Playwright's additions to CSS that narrow the element they are attached to: where one is, and what it says.
fn pseudo(css: &str) -> Option<(std::ops::Range<usize>, &str, Option<String>)> {
    const NAMES: [&str; 5] = [":has-text", ":text-is", ":nth-match", ":visible", ":text"];
    css.match_indices(':').find_map(|(start, _)| {
        let name = NAMES.into_iter().find(|name| css[start..].starts_with(name))?;
        let rest = &css[start + name.len()..];
        if let Some(inside) = rest.strip_prefix('(') {
            let inside = inside.trim_start();
            let quote = inside.chars().next().filter(|quote| matches!(quote, '"' | '\''))?;
            let (mut text, mut characters) = (String::new(), inside.char_indices().skip(1));
            while let Some((at, character)) = characters.next() {
                if character == quote {
                    let end = at + 1 + inside[at + 1..].find(')')? + 1;
                    let whole = css.len() - inside.len() + end;
                    return Some((start..whole, &name[1..], Some(text)));
                }
                text.push(if character == '\\' { characters.next()?.1 } else { character });
            }
            return None;
        }
        let ends_here = !rest.starts_with(|next: char| next.is_alphanumeric() || next == '-' || next == '_');
        ends_here.then(|| (start..start + name.len(), &name[1..], None))
    })
}

fn parse_css(whole: &str) -> Flow<Vec<Part>> {
    let mut parts = Vec::new();
    let mut rest = whole;
    while let Some((range, name, text)) = pseudo(rest) {
        let (before, after) = (rest[..range.start].trim(), &rest[range.end..]);
        let is_descendant = after.starts_with(char::is_whitespace) && !after.trim_start().starts_with(['>', '+', '~']);
        if whole.contains(',') || !(after.is_empty() || is_descendant || after.starts_with(':')) {
            return Err(Stop::gap(format_args!("the selector '{whole}', where \":{name}\" is combined with other CSS,")));
        }
        if !before.is_empty() {
            parts.push(css(before));
        }
        parts.push(match name {
            "visible" => json!({ "kind": "filter", "visible": true }),
            "has-text" => json!({ "kind": "filter", "hasText": text }),
            _ => return Err(Stop::gap(format_args!("\":{name}\" in selectors"))),
        });
        rest = after;
    }
    if !rest.trim().is_empty() {
        parts.push(css(rest.trim()));
    }
    Ok(parts)
}

pub fn parse(selector: &str) -> Flow<Vec<Part>> {
    let mut parts = Vec::new();
    for piece in selector.split(">>").map(str::trim) {
        let is_name = |name: &str| {
            !name.is_empty() && name.chars().all(|character| character.is_alphanumeric() || "-_".contains(character))
        };
        if piece.starts_with("//") || piece.starts_with("..") || piece.starts_with("(//") {
            parts.push(json!({ "kind": "xpath", "value": piece }));
        } else if let Some((name, value)) = piece.split_once('=').filter(|(name, _)| is_name(name)) {
            parts.extend(engine(name, value)?);
        } else {
            parts.extend(parse_css(piece)?);
        }
    }
    Ok(parts)
}

fn shown(value: &Value) -> String {
    match value {
        Value::Text(text) => format!("'{text}'"),
        other => other.to_text(),
    }
}

pub fn show_options(options: &Fields) -> String {
    let shown: Vec<_> = options
        .iter()
        .filter(|(_, value)| !matches!(value, Value::Undefined))
        .map(|(name, value)| format!("{name}: {}", shown(value)))
        .collect();
    if shown.is_empty() { String::new() } else { format!("{{ {} }}", shown.join(", ")) }
}

pub fn filter(options: &Fields) -> Part {
    let mut part = serde_json::Map::from_iter([("kind".to_owned(), "filter".into())]);
    for name in ["hasText", "hasNotText", "visible"] {
        part.extend(options.get(name).and_then(Value::to_json).map(|value| (name.to_owned(), value)));
    }
    for name in ["has", "hasNot"] {
        let locator: Option<Rc<Locator>> = options.get(name).and_then(Value::as_host);
        part.extend(locator.map(|locator| (name.to_owned(), locator.parts.clone().into())));
    }
    part.into()
}

/// Goes on from `base` with `added`. Locators that `added` was made of say which frame they belong to, which has to
/// be the one of `base`.
pub fn join(base: &[Part], added: Vec<Part>) -> Flow<Vec<Part>> {
    let frame_of = |parts: &[Part]| parts.first().and_then(|part| part.get("id")).cloned();
    let frame = frame_of(base);
    let belongs = |parts: &mut Vec<Part>| {
        match frame_of(parts) {
            Some(own) if Some(&own) == frame.as_ref() => drop(parts.remove(0)),
            None if frame.is_none() => {}
            _ => return Err(Stop::error("Locators must belong to the same frame.")),
        }
        Ok(())
    };
    let mut parts = base.to_vec();
    for mut part in added {
        for name in ["has", "hasNot", "other", "locator"] {
            if let Some(Part::Array(inner)) = part.get_mut(name) {
                belongs(inner)?;
            }
        }
        match part {
            Part::Object(mut fields) if fields.contains_key("locator") => {
                parts.extend(fields.remove("locator").and_then(|inner| inner.as_array().cloned()).unwrap_or_default());
            }
            part => parts.push(part),
        }
    }
    Ok(parts)
}

/// The methods that pages and locators share for finding elements: the parts they add, and how a report calls them.
pub fn find(world: &World, method: &str, arguments: &[Value]) -> Flow<Option<(Vec<Part>, String)>> {
    let first = arguments.first().cloned().unwrap_or_default();
    let options = match arguments.get(1) {
        Some(Value::Object(object)) => object.fields.borrow().clone(),
        _ => Fields::new(),
    };
    let value = first.to_json().unwrap_or_default();
    let exact = options.get("exact").is_some_and(Value::is_true);
    let attribute = |name: &str| json!({ "kind": "attribute", "name": name, "value": value, "exact": exact });
    let parts = match method {
        "locator" => match (&first, first.as_host::<Locator>()) {
            (_, Some(locator)) => {
                let part = json!({ "locator": locator.parts });
                return Ok(Some((vec![part], format!("locator({})", locator.title))));
            }
            (Value::Text(selector), _) => {
                let mut parts = parse(selector)?;
                if !options.is_empty() {
                    parts.push(filter(&options));
                }
                parts
            }
            _ => return Err(Stop::type_error("locator() needs a selector")),
        },
        "getByRole" => {
            let mut part: serde_json::Map<_, _> =
                options.iter().filter_map(|(name, value)| Some((name.to_string(), value.to_json()?))).collect();
            part.insert("kind".to_owned(), "role".into());
            part.insert("role".to_owned(), value);
            vec![part.into()]
        }
        "getByText" => vec![json!({ "kind": "text", "value": value, "exact": exact })],
        "getByLabel" => vec![json!({ "kind": "label", "value": value, "exact": exact })],
        "getByTestId" => {
            let name = world.option("testIdAttribute").as_text().map_or("data-testid".to_owned(), ToString::to_string);
            vec![json!({ "kind": "attribute", "name": name, "value": value, "exact": true })]
        }
        "getByPlaceholder" => vec![attribute("placeholder")],
        "getByAltText" => vec![attribute("alt")],
        "getByTitle" => vec![attribute("title")],
        _ => return Ok(None),
    };
    let options = show_options(&options);
    let separator = if options.is_empty() { "" } else { ", " };
    Ok(Some((parts, format!("{method}({}{separator}{options})", shown(&first)))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(selector: &str) -> String {
        serde_json::Value::from(parse(selector).unwrap_or_default()).to_string()
    }

    #[test]
    fn reads_selectors() {
        assert_eq!(parts("li.done"), r#"[{"kind":"css","value":"li.done"}]"#);
        assert_eq!(
            parts("li:has-text(\"it's\") a"),
            r#"[{"kind":"css","value":"li"},{"kind":"filter","hasText":"it's"},{"kind":"css","value":"a"}]"#
        );
        assert_eq!(parts("ul >> text='Milk'"), r#"[{"kind":"css","value":"ul"},{"kind":"text","value":"Milk","exact":true}]"#);
        assert_eq!(
            parts("a[href='x=y']:visible"),
            r#"[{"kind":"css","value":"a[href='x=y']"},{"kind":"filter","visible":true}]"#
        );
        assert!(parse("a:has-text('b') > c").is_err());
    }

    #[test]
    fn turns_globs_into_patterns() {
        assert_eq!(glob("**/*.spec.{ts,js}"), r"(?:.*/)?[^/]*\.spec\.(?:ts|js)");
        assert_eq!(glob("**/@(a|b)?"), r"(?:.*/)?(?:a|b)\?");
    }
}
