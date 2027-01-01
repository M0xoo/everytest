//! Finding elements by all that is known about them and by what is around them, the way Maestro does.

use everytest_plugin_sdk::{Pattern, PluginError, Result};
use serde_json::{Value, json};

use crate::screen::{Area, Element, Screen};

const LONG_TEXT: usize = 200;
/// How far the sides of a square may differ.
const NEARLY: f64 = 0.03;

/// A pattern for the whole text in any case, or the text itself where it is no valid pattern.
struct Whole {
    source: String,
    pattern: Option<Pattern>,
}

impl Whole {
    fn new(source: &str) -> Self {
        let pattern = Pattern::parse(&json!({ "regex": format!("^(?:{source})$"), "flags": "is" }), false).ok();
        Self { source: source.to_owned(), pattern }
    }

    fn is(&self, text: &str) -> bool {
        text == self.source || self.pattern.as_ref().is_some_and(|pattern| pattern.is_in(text))
    }

    fn is_said_by(&self, element: &Element) -> bool {
        let texts = [&element.text, &element.placeholder, &element.label];
        texts.into_iter().filter(|text| !text.is_empty()).any(|text| self.is(text) || self.is(&text.replace('\n', " ")))
    }
}

fn distance(one: &Area, other: &Area) -> f64 {
    let (one, other) = (one.middle(), other.middle());
    (one.x - other.x).hypot(one.y - other.y)
}

/// A selector may be a text only.
fn field<'a>(selector: &'a Value, name: &str) -> Option<&'a Value> {
    if name == "text" && !selector.is_object() {
        return Some(selector).filter(|text| !text.is_null());
    }
    selector.get(name).filter(|value| !value.is_null())
}

fn text(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), ToOwned::to_owned)
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.trim().parse().ok())
}

/// Whether an element is what the selector says of itself; nothing if it only speaks of others.
fn own_rule(selector: &Value) -> Result<Option<impl Fn(&Element) -> bool>> {
    let said = field(selector, "text").map(|wanted| Whole::new(&text(wanted)));
    let id = field(selector, "id").map(|wanted| Whole::new(&text(wanted)));
    let flag = |name| field(selector, name).map(|wanted| wanted == &Value::Bool(true) || wanted == "true");
    let (enabled, selected, checked, focused) = (flag("enabled"), flag("selected"), flag("checked"), flag("focused"));
    let size = |name| field(selector, name).and_then(number);
    let (width, height, tolerance) = (size("width"), size("height"), size("tolerance").unwrap_or_default());
    let traits = field(selector, "traits").map(text).unwrap_or_default();
    let traits: Vec<_> = traits.split_whitespace().map(str::to_lowercase).collect();
    if let Some(unknown) = traits.iter().find(|name| !["text", "square", "long-text"].contains(&&***name)) {
        return Err(PluginError::invalid(format!("unknown trait \"{unknown}\"; there is text, square and long-text")));
    }
    let css = field(selector, "css").map(text);
    let is_any = said.is_some()
        || css.is_some()
        || id.is_some()
        || [enabled, selected, checked, focused].iter().any(Option::is_some)
        || width.or(height).is_some()
        || !traits.is_empty();
    Ok(is_any.then_some(move |element: &Element| {
        let (across, down) = (element.area.right - element.area.left, element.area.bottom - element.area.top);
        let is_like = |wanted: Option<bool>, is: bool| wanted.is_none_or(|wanted| wanted == is);
        let is_long = |wanted: Option<f64>, is: f64| wanted.is_none_or(|wanted| (is - wanted).abs() <= tolerance);
        let name = element.id.rsplit_once('/').map_or(&*element.id, |(_, name)| name);
        said.as_ref().is_none_or(|said| said.is_said_by(element))
            && id.as_ref().is_none_or(|id| !element.id.is_empty() && (id.is(&element.id) || id.is(name)))
            && css.as_ref().is_none_or(|css| element.css.contains(css))
            && is_like(enabled, element.is_enabled)
            && is_like(selected, element.is_selected)
            && is_like(checked, element.is_checked == Some(true))
            && is_like(focused, element.is_focused)
            && is_long(width, across)
            && is_long(height, down)
            && traits.iter().all(|name| match &**name {
                "text" => !element.text.is_empty(),
                "long-text" => element.text.chars().count() > LONG_TEXT,
                _ => (1.0 - across / down).abs() < NEARLY,
            })
    }))
}

/// What a selector means, the one to use first.
pub fn matching(screen: &Screen, selector: &Value) -> Result<Vec<usize>> {
    let there: Vec<_> = (0..screen.elements.len()).filter(|element| screen.elements[*element].is_visible).collect();
    let within = match field(selector, "childOf") {
        // Of those that are like the outer one, the first counts.
        Some(outer) => match matching(screen, outer)?.first() {
            Some(outer) => there
                .into_iter()
                .filter(|element| element == outer || screen.around(*element).any(|around| around == *outer))
                .collect(),
            None => return Ok(Vec::new()),
        },
        None => there,
    };
    among(screen, selector, &within)
}

/// Whether one area is on a certain side of another.
type Side = fn(&Area, &Area) -> bool;

fn among(screen: &Screen, selector: &Value, there: &[usize]) -> Result<Vec<usize>> {
    let area = |element: usize| &screen.elements[element].area;
    let mut found = there.to_vec();
    if let Some(is_it) = own_rule(selector)? {
        found.retain(|element| is_it(&screen.elements[*element]));
        // The innermost of those inside each other.
        let outer: Vec<_> = found.iter().flat_map(|element| screen.around(*element)).collect();
        found.retain(|element| !outer.contains(element));
    }
    let sides: [(&str, Side); 4] = [
        ("below", |one, other| one.top > other.top),
        ("above", |one, other| one.top < other.top),
        ("leftOf", |one, other| one.left < other.left),
        ("rightOf", |one, other| one.left > other.left),
    ];
    for (name, is_there) in sides {
        let Some(other) = field(selector, name) else { continue };
        let others = among(screen, other, there)?;
        let nearest = |element: usize| {
            let fitting = others.iter().filter(|other| is_there(area(element), area(**other)));
            fitting.map(|other| distance(area(element), area(*other))).min_by(f64::total_cmp)
        };
        let mut near: Vec<_> = found.iter().filter_map(|element| Some((*element, nearest(*element)?))).collect();
        near.sort_by(|(_, one), (_, other)| one.total_cmp(other));
        found = near.into_iter().map(|(element, _)| element).collect();
    }
    if let Some(child) = field(selector, "containsChild") {
        let children = among(screen, child, there)?;
        found.retain(|element| children.iter().any(|child| screen.elements[*child].parent == Some(*element)));
    }
    for inner in field(selector, "containsDescendants").and_then(Value::as_array).into_iter().flatten() {
        let inner = among(screen, inner, there)?;
        found.retain(|element| inner.iter().any(|inner| screen.around(*inner).any(|outer| outer == *element)));
    }
    match field(selector, "index").and_then(number) {
        Some(index) => {
            found.sort_by(|one, other| {
                area(*one).top.total_cmp(&area(*other).top).then(area(*one).left.total_cmp(&area(*other).left))
            });
            let count = found.len();
            let at = if index < 0.0 { index + count as f64 } else { index };
            found = if at < 0.0 { Vec::new() } else { found.get(at as usize).copied().into_iter().collect() };
        }
        None if screen.in_order => {}
        // Something to press comes before a text that says the same.
        None => found.sort_by_key(|element| matches!(&*screen.elements[*element].role, "" | "text" | "heading" | "img")),
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(parent: Option<usize>, role: &str, text: &str, left: f64, top: f64) -> Element {
        let area = Area { left, top, right: left + 100.0, bottom: top + 20.0 };
        let (role, text) = (role.to_owned(), text.to_owned());
        Element { parent, role, text, area, is_visible: true, is_enabled: true, ..Element::default() }
    }

    fn found(selector: &Value) -> Vec<usize> {
        let mut elements = vec![
            element(None, "", "", 0.0, 0.0),
            element(Some(0), "text", "Save", 0.0, 10.0),
            element(Some(0), "button", "Save", 0.0, 100.0),
            element(Some(0), "list", "Name\nAda", 0.0, 200.0),
            element(Some(3), "text", "Item 1", 0.0, 210.0),
            element(Some(3), "text", "Item 2", 200.0, 210.0),
            element(Some(0), "text", "Total (3)", 0.0, 400.0),
        ];
        elements[2].id = "com.app:id/save".into();
        elements[2].is_enabled = false;
        matching(&Screen { elements, ..Screen::default() }, selector).unwrap()
    }

    #[test]
    fn takes_the_whole_text_in_any_case() {
        assert_eq!(found(&json!("save")), [2, 1]);
        assert_eq!(found(&json!("sav")), [0; 0]);
        assert_eq!(found(&json!("item \\d")), [4, 5]);
        assert_eq!(found(&json!("name ada")), [3]);
        assert_eq!(found(&json!("Total (3)")), [6]);
        assert_eq!(found(&json!("a|save")), [2, 1]);
    }

    #[test]
    fn knows_ids_states_and_places() {
        assert_eq!(found(&json!({ "id": "save" })), [2]);
        assert_eq!(found(&json!({ "text": "Save", "enabled": true })), [1]);
        assert_eq!(found(&json!({ "text": "Save", "index": 0 })), [1]);
        assert_eq!(found(&json!({ "text": "Save", "index": "-1" })), [2]);
        assert_eq!(found(&json!({ "text": "Item.*", "rightOf": "Item 1" })), [5]);
        assert_eq!(found(&json!({ "text": "Save", "below": { "text": "Save", "index": 0 } })), [2]);
        assert_eq!(found(&json!({ "containsChild": "Item 2" })), [3]);
        assert_eq!(found(&json!({ "text": "Item.*", "childOf": { "text": "Save" } })), [0; 0]);
        assert_eq!(found(&json!({ "text": "Item.*", "childOf": { "text": "Name.*" } })), [4, 5]);
        assert_eq!(found(&json!({ "text": "Name.*", "containsDescendants": ["Item 1", "Item 2"] })), [3]);
    }
}
