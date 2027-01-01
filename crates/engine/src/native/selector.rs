//! What tests write to say which elements they mean.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use everytest_language::Name;
use serde_json::json;

use super::{
    World,
    browser::{Locator, argument},
    handles::code_of,
    looks,
    scripts::init_script,
    value::{Fields, Flow, Host, Local, Stop, Value},
};

pub const METHODS: &[&str] = &["register", "setTestIdAttribute"];

/// `selectors`, and what the tests of a worker told it.
#[derive(Default)]
pub struct Selectors {
    test_id: RefCell<Option<Value>>,
    /// The source of each engine that a test brought, by its name.
    engines: RefCell<HashMap<String, String>>,
}

/// JavaScript that makes an engine.
fn script_of(world: &World, script: &Value) -> Flow<String> {
    match script {
        Value::InPage(_) | Value::Function(_) => Ok(format!("({})()", code_of(world, script)?)),
        other => init_script(world, other, &Value::Undefined),
    }
}

impl Host for Selectors {
    fn kind(&self) -> &'static str {
        "Selectors"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let first = argument(&arguments, 0);
            match &*method {
                "setTestIdAttribute" => *self.test_id.borrow_mut() = Some(first),
                "register" => {
                    let (name, source) = (first.to_text(), script_of(&world, &argument(&arguments, 1))?);
                    if !name.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-')) {
                        return Err(Stop::error("Selector engine name may only contain [a-zA-Z0-9_] characters"));
                    }
                    if ENGINES.contains(&&*name) {
                        return Err(Stop::error(format!("\"{name}\" is a predefined selector engine")));
                    }
                    if self.engines.borrow().contains_key(&name) {
                        return Err(Stop::error(format!("\"{name}\" selector engine has been already registered")));
                    }
                    self.engines.borrow_mut().insert(name, source);
                }
                _ => return Err(Stop::gap(format_args!("selectors.{method}()"))),
            }
            Ok(Value::Undefined)
        })
    }
}

/// Those that are there without being registered.
const ENGINES: &[&str] =
    &["aria-ref", "css", "xpath", "text", "id", "data-testid", "nth", "visible", "data-test", "data-test-id", "role"];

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

pub fn css(value: &str) -> Part {
    json!({ "kind": "css", "value": value })
}

fn unquoted(text: &str) -> Option<&str> {
    ['"', '\''].iter().find_map(|quote| text.strip_prefix(*quote)?.strip_suffix(*quote))
}

fn engine(name: &str, value: &str, own: &Selectors) -> Flow<Vec<Part>> {
    Ok(vec![match name {
        "css" => css(value),
        "aria-ref" => looks::called_by(value),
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
        "data-test" | "data-test-id" => json!({ "kind": "attribute", "name": name, "value": value, "exact": true }),
        "role" => role(value)?,
        _ => match own.engines.borrow().get(name) {
            Some(source) => json!({ "kind": "custom", "name": name, "source": source, "value": value }),
            None => return Err(Stop::error(format!("Unknown engine \"{name}\" while parsing selector {name}={value}"))),
        },
    }])
}

/// Reads `button[name="Save"i][pressed]`.
fn role(value: &str) -> Flow<Part> {
    let (role, mut rest) = value.split_at(value.find('[').unwrap_or(value.len()));
    let mut part = json!({ "kind": "role", "role": role.trim() });
    let invalid = || Stop::error(format!("Error while parsing selector `role={value}`"));
    while !rest.trim().is_empty() {
        let inside = rest.trim_start().strip_prefix('[').ok_or_else(invalid)?;
        let end = end_of_attribute(inside).ok_or_else(invalid)?;
        let (attribute, after) = (inside[..end].trim(), &inside[end + 1..]);
        rest = after;
        let Some((name, wanted)) = attribute.split_once('=') else {
            part[state(attribute)?] = true.into();
            continue;
        };
        let wanted = wanted.trim();
        let kind = name.chars().last().filter(|kind| "*^$|~".contains(*kind));
        let name = name.trim_end_matches(|character| "*^$|~".contains(character)).trim();
        if name != "name" {
            part[state(name)?] = wanted
                .parse::<i64>()
                .map(Part::from)
                .or_else(|_| wanted.parse::<bool>().map(Part::from))
                .unwrap_or_else(|_| wanted.into());
            continue;
        }
        let ignores_case = wanted.ends_with(['i', 's']) && unquoted(wanted).is_none() && !wanted.starts_with('/');
        let text = if ignores_case { wanted[..wanted.len() - 1].trim_end() } else { wanted };
        let flags = if ignores_case && wanted.ends_with('i') { "i" } else { "" };
        part[name] = if let Some((regex, flags)) = wanted.strip_prefix('/').and_then(|regex| regex.rsplit_once('/')) {
            json!({ "regex": regex, "flags": flags })
        } else {
            let text = unquoted(text).unwrap_or(text).replace("\\\"", "\"").replace("\\'", "'");
            let escaped = regress::escape(&text);
            match kind {
                None if flags.is_empty() => {
                    part["exact"] = true.into();
                    text.into()
                }
                None => json!({ "regex": format!("^{escaped}$"), "flags": flags }),
                Some('^') => json!({ "regex": format!("^{escaped}"), "flags": flags }),
                Some('$') => json!({ "regex": format!("{escaped}$"), "flags": flags }),
                Some('|') => json!({ "regex": format!("^{escaped}(?:-|$)"), "flags": flags }),
                Some('~') => json!({ "regex": format!("(?:^|\\s){escaped}(?:\\s|$)"), "flags": flags }),
                Some(_) => json!({ "regex": escaped, "flags": flags }),
            }
        };
    }
    Ok(part)
}

/// What `getByRole` calls a state.
fn state(name: &str) -> Flow<&str> {
    match name {
        "include-hidden" => Ok("includeHidden"),
        "checked" | "disabled" | "expanded" | "level" | "pressed" | "selected" => Ok(name),
        _ => Err(Stop::error(format!("Unknown attribute \"{name}\" of a role selector"))),
    }
}

/// Where the `]` is that no quotes or slashes enclose.
fn end_of_attribute(text: &str) -> Option<usize> {
    let mut quote = None;
    let mut characters = text.char_indices();
    while let Some((at, character)) = characters.next() {
        match character {
            '\\' => drop(characters.next()),
            '"' | '\'' | '/' if quote == Some(character) => quote = None,
            '"' | '\'' | '/' if quote.is_none() => quote = Some(character),
            ']' if quote.is_none() => return Some(at),
            _ => {}
        }
    }
    None
}

/// The pieces between the `>>` that no quotes enclose.
fn pieces(selector: &str) -> Vec<&str> {
    let (mut pieces, mut start, mut quote) = (Vec::new(), 0, None);
    let mut characters = selector.char_indices();
    while let Some((at, character)) = characters.next() {
        match character {
            '\\' => drop(characters.next()),
            '"' | '\'' | '`' if quote == Some(character) => quote = None,
            '"' | '\'' | '`' if quote.is_none() && selector[at + 1..].contains(character) => quote = Some(character),
            '>' if quote.is_none() && at >= start && selector[at..].starts_with(">>") => {
                pieces.push(selector[start..at].trim());
                start = at + 2;
            }
            _ => {}
        }
    }
    pieces.push(selector[start..].trim());
    pieces
}

pub fn parse(selector: &str, own: &Selectors) -> Flow<Vec<Part>> {
    let mut parts = Vec::new();
    for piece in pieces(selector) {
        let is_name = |name: &str| {
            !name.is_empty() && name.chars().all(|character| character.is_alphanumeric() || "-_".contains(character))
        };
        if piece.starts_with("//") || piece.starts_with("..") || piece.starts_with("(//") {
            parts.push(json!({ "kind": "xpath", "value": piece }));
        } else if let Some((name, value)) = piece.split_once('=').filter(|(name, _)| is_name(name)) {
            parts.extend(engine(name, value, own)?);
        } else {
            parts.push(css(piece));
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
        _ => Fields::default(),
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
                let mut parts = parse(selector, &world.selectors)?;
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
            let told = world.selectors.test_id.borrow().clone();
            let name = told
                .unwrap_or_else(|| world.option("testIdAttribute"))
                .as_text()
                .map_or("data-testid".to_owned(), ToString::to_string);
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
        serde_json::Value::from(parse(selector, &Selectors::default()).unwrap_or_default()).to_string()
    }

    #[test]
    fn reads_selectors() {
        assert_eq!(parts("li.done"), r#"[{"kind":"css","value":"li.done"}]"#);
        assert_eq!(parts("ul >> text='Milk'"), r#"[{"kind":"css","value":"ul"},{"kind":"text","value":"Milk","exact":true}]"#);
        assert_eq!(
            parts("a:text-is('b >> c') > i >> nth=1"),
            r#"[{"kind":"css","value":"a:text-is('b >> c') > i"},{"kind":"nth","index":1}]"#
        );
        assert_eq!(
            parts(r#"role=button[name="a [b]"][pressed=true] >> role=heading[level=2][name="x."i][checked]"#),
            r#"[{"kind":"role","role":"button","exact":true,"name":"a [b]","pressed":true},{"kind":"role","role":"heading","level":2,"name":{"regex":"^x\\.$","flags":"i"},"checked":true}]"#
        );
        assert_eq!(parts("role=link[name=/a/i]"), r#"[{"kind":"role","role":"link","name":{"regex":"a","flags":"i"}}]"#);
        assert_eq!(parts("role=link[name^='a.']"), r#"[{"kind":"role","role":"link","name":{"regex":"^a\\.","flags":""}}]"#);
        assert_eq!(parts("text=it's >> b"), r#"[{"kind":"text","value":"it's"},{"kind":"css","value":"b"}]"#);
    }

    #[test]
    fn turns_globs_into_patterns() {
        assert_eq!(glob("**/*.spec.{ts,js}"), r"(?:.*/)?[^/]*\.spec\.(?:ts|js)");
        assert_eq!(glob("**/@(a|b)?"), r"(?:.*/)?(?:a|b)\?");
    }
}
