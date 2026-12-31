//! `new UiSelector().text("…")` and `new UiScrollable(…)`: the Java that tests send, read and answered without Java.

use crate::{
    failure::{Failure, Result},
    tree::{Node, Tree},
};

/// `new Class(arguments).method(arguments)…`
#[derive(Debug, Clone, PartialEq)]
pub struct Built {
    pub class: String,
    pub arguments: Vec<Value>,
    pub calls: Vec<(String, Vec<Value>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Number(i64),
    Bool(bool),
    Built(Built),
}

struct Reader<'a> {
    text: &'a str,
    rest: &'a str,
}

impl Reader<'_> {
    fn wrong(&self, why: &str) -> Failure {
        Failure::selector(format!("`{}` cannot be read: {why}, at `{}`", self.text, self.rest))
    }

    fn take(&mut self, sign: &str) -> bool {
        let next = self.rest.trim_start().strip_prefix(sign);
        self.rest = next.unwrap_or(self.rest);
        next.is_some()
    }

    fn need(&mut self, sign: &str) -> Result<()> {
        if self.take(sign) { Ok(()) } else { Err(self.wrong(&format!("a `{sign}` is missing"))) }
    }

    fn name(&mut self) -> Result<String> {
        self.rest = self.rest.trim_start();
        let end = self.rest.find(|next: char| !next.is_alphanumeric() && next != '_').unwrap_or(self.rest.len());
        if end == 0 {
            return Err(self.wrong("a name is missing"));
        }
        let (name, rest) = self.rest.split_at(end);
        self.rest = rest;
        Ok(name.to_owned())
    }

    fn arguments(&mut self) -> Result<Vec<Value>> {
        self.need("(")?;
        let mut found = Vec::new();
        while !self.take(")") {
            if !found.is_empty() {
                self.need(",")?;
            }
            found.push(self.value()?);
        }
        Ok(found)
    }

    fn text(&mut self) -> Result<String> {
        let mut text = String::new();
        let mut characters = self.rest.char_indices();
        while let Some((at, next)) = characters.next() {
            match next {
                '"' => {
                    self.rest = &self.rest[at + 1..];
                    return Ok(text);
                }
                '\\' => match characters.next().map(|(_, escaped)| escaped) {
                    Some('n') => text.push('\n'),
                    Some('t') => text.push('\t'),
                    Some('r') => text.push('\r'),
                    Some('u') => {
                        let code: String = characters.by_ref().take(4).map(|(_, digit)| digit).collect();
                        let character = u32::from_str_radix(&code, 16).ok().and_then(char::from_u32);
                        text.push(character.ok_or_else(|| self.wrong("a `\\u` needs four digits"))?);
                    }
                    Some(other) => text.push(other),
                    None => break,
                },
                other => text.push(other),
            }
        }
        Err(self.wrong("a text does not end"))
    }

    fn value(&mut self) -> Result<Value> {
        if self.take("\"") {
            return self.text().map(Value::Text);
        }
        self.rest = self.rest.trim_start();
        let digits = self.rest.find(|next: char| !next.is_ascii_digit() && next != '-').unwrap_or(self.rest.len());
        if digits > 0 {
            let (number, rest) = self.rest.split_at(digits);
            let number = number.parse().map_err(|_| self.wrong("a number cannot be read"))?;
            self.rest = rest;
            return Ok(Value::Number(number));
        }
        let begin = self.rest;
        match &*self.name()? {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            name => {
                self.rest = begin;
                // Appium takes it without `new` as well.
                self.built(name != "new").map(Value::Built)
            }
        }
    }

    fn built(&mut self, is_short: bool) -> Result<Built> {
        if !is_short {
            self.need("new")?;
        }
        let mut class = self.name()?;
        while self.take(".") {
            class = self.name()?;
        }
        let mut built = Built { class, arguments: self.arguments()?, calls: Vec::new() };
        while self.take(".") {
            built.calls.push((self.name()?, self.arguments()?));
        }
        Ok(built)
    }
}

/// Reads one or more of them, which are separated by `;`.
pub fn read(text: &str) -> Result<Vec<Built>> {
    let mut reader = Reader { text, rest: text };
    let mut found = Vec::new();
    while !reader.rest.trim().is_empty() {
        let is_short = !reader.rest.trim_start().starts_with("new ");
        found.push(reader.built(is_short)?);
        if !reader.take(";") && !reader.rest.trim().is_empty() {
            return Err(reader.wrong("it goes on after its end"));
        }
    }
    if found.is_empty() { Err(reader.wrong("there is nothing")) } else { Ok(found) }
}

type Condition = Box<dyn Fn(&Tree, usize) -> bool>;

/// What a `UiSelector` asks for.
struct Selector<'b> {
    conditions: Vec<Condition>,
    instance: Option<usize>,
    child: Option<&'b Built>,
    parent: Option<&'b Built>,
}

fn attribute(name: &'static str, fits: impl Fn(&str) -> bool + 'static) -> Condition {
    Box::new(move |tree, node| tree.nodes[node].get(name).is_some_and(&fits))
}

/// Java's regular expressions have to fit the whole text.
pub fn whole(pattern: &str, more: &str) -> Result<regress::Regex> {
    let (flags, pattern) = match pattern.strip_prefix("(?").and_then(|rest| rest.split_once(')')) {
        Some((flags, rest)) if flags.chars().all(|flag| flag.is_ascii_lowercase()) => (flags, rest),
        _ => ("", pattern),
    };
    regress::Regex::with_flags(&format!("^(?:{pattern})$"), &*format!("{flags}{more}"))
        .map_err(|error| Failure::selector(format!("the regular expression `{pattern}` cannot be read: {error}")))
}

fn selector(built: &Built) -> Result<Selector<'_>> {
    if built.class != "UiSelector" {
        return Err(Failure::selector(format!("a UiSelector was expected, and not a {}", built.class)));
    }
    let mut selector = Selector { conditions: Vec::new(), instance: None, child: None, parent: None };
    for (name, arguments) in &built.calls {
        let wrong = || Failure::selector(format!("`{name}()` of UiSelector does not take {arguments:?}"));
        let condition = match (&**name, &**arguments) {
            ("text", [Value::Text(text)]) => {
                let text = text.clone();
                attribute("text", move |said| said == text)
            }
            ("textContains" | "textStartsWith" | "descriptionContains" | "descriptionStartsWith", [Value::Text(text)]) => {
                let text = text.to_lowercase();
                let is_start = name.ends_with("StartsWith");
                attribute(if name.starts_with("text") { "text" } else { "content-desc" }, move |said| {
                    let said = said.to_lowercase();
                    if is_start { said.starts_with(&text) } else { said.contains(&text) }
                })
            }
            ("description", [Value::Text(text)]) => {
                let text = text.clone();
                attribute("content-desc", move |said| said == text)
            }
            ("resourceId", [Value::Text(text)]) => {
                let text = text.clone();
                attribute("resource-id", move |said| said == text)
            }
            ("className", [Value::Text(text)]) => {
                let text = text.clone();
                attribute("class", move |said| said == text)
            }
            ("packageName", [Value::Text(text)]) => {
                let text = text.clone();
                attribute("package", move |said| said == text)
            }
            (
                "textMatches" | "descriptionMatches" | "resourceIdMatches" | "classNameMatches" | "packageNameMatches",
                [Value::Text(pattern)],
            ) => {
                let of = match &**name {
                    "textMatches" => "text",
                    "descriptionMatches" => "content-desc",
                    "resourceIdMatches" => "resource-id",
                    "classNameMatches" => "class",
                    _ => "package",
                };
                let pattern = whole(pattern, "")?;
                attribute(of, move |said| pattern.find(said).is_some())
            }
            (
                "checkable" | "checked" | "clickable" | "enabled" | "focusable" | "focused" | "longClickable" | "scrollable"
                | "selected",
                [] | [Value::Bool(_)],
            ) => {
                let of = ["checkable", "checked", "clickable", "enabled", "focusable", "focused", "scrollable", "selected"];
                let of = of.into_iter().find(|known| known == name).unwrap_or("long-clickable");
                let wanted = arguments.first() != Some(&Value::Bool(false));
                Box::new(move |tree: &Tree, node: usize| tree.nodes[node].is(of) == wanted)
            }
            ("index", [Value::Number(index)]) => {
                let index = index.to_string();
                attribute("index", move |said| said == index)
            }
            ("instance", [Value::Number(instance)]) => {
                selector.instance = Some(usize::try_from(*instance).map_err(|_| wrong())?);
                continue;
            }
            ("childSelector", [Value::Built(child)]) => {
                selector.child = Some(child);
                continue;
            }
            ("fromParent", [Value::Built(other)]) => {
                selector.parent = Some(other);
                continue;
            }
            _ => return Err(wrong()),
        };
        selector.conditions.push(condition);
    }
    Ok(selector)
}

/// The elements in the subtree of `root` that a `UiSelector` is for.
pub fn find(tree: &Tree, built: &Built, root: usize) -> Result<Vec<usize>> {
    let selector = selector(built)?;
    let fits =
        |node: &usize| !tree.nodes[*node].key.is_empty() && selector.conditions.iter().all(|condition| condition(tree, *node));
    let mut found: Vec<_> = (root..tree.nodes[root].end).filter(fits).collect();
    if let Some(instance) = selector.instance {
        found = found.get(instance).copied().into_iter().collect();
    }
    let (inner, outer) = match (selector.child, selector.parent) {
        (Some(child), _) => (child, found),
        (None, Some(other)) => (other, found.iter().filter_map(|node| tree.nodes[*node].parent).collect()),
        (None, None) => return Ok(found),
    };
    // Each gives the first one in it, until one has none.
    let mut firsts = Vec::new();
    for outer in outer {
        let Some(first) = find(tree, inner, outer)?.first().copied() else { break };
        firsts.push(first);
    }
    Ok(firsts)
}

/// How a `UiScrollable` looks for something.
#[derive(Debug, PartialEq)]
pub struct Scroll<'b> {
    /// What scrolls.
    pub list: &'b Built,
    pub is_horizontal: bool,
    pub at_most: Option<usize>,
    pub goal: Goal<'b>,
}

#[derive(Debug, PartialEq)]
pub enum Goal<'b> {
    /// Until this can be seen.
    Seen(Built),
    /// So many times, or to the end: forward or back. The answer is what scrolls.
    Moved { is_forward: bool, to_the_end: bool },
    /// What is in an element of the list that itself has this in it.
    Child { of: &'b Built, with: Built },
}

fn by(method: &str, value: Value) -> Built {
    Built { class: "UiSelector".to_owned(), arguments: Vec::new(), calls: vec![(method.to_owned(), vec![value])] }
}

pub fn scroll(built: &Built) -> Result<Option<Scroll<'_>>> {
    if built.class != "UiScrollable" {
        return Ok(None);
    }
    let [Value::Built(list)] = &*built.arguments else {
        return Err(Failure::selector("a UiScrollable needs a UiSelector of what scrolls"));
    };
    let (mut is_horizontal, mut at_most, mut goal) = (false, None, None);
    for (name, arguments) in &built.calls {
        goal = Some(match (&**name, &**arguments) {
            ("setAsHorizontalList", []) => {
                is_horizontal = true;
                continue;
            }
            ("setAsVerticalList", []) => {
                is_horizontal = false;
                continue;
            }
            ("setMaxSearchSwipes", [Value::Number(count)]) => {
                at_most = usize::try_from(*count).ok();
                continue;
            }
            // Only change how it is done.
            ("setSwipeDeadZonePercentage", _) => continue,
            ("scrollIntoView", [Value::Built(wanted)]) => Goal::Seen(wanted.clone()),
            ("scrollTextIntoView", [text @ Value::Text(_)]) => Goal::Seen(by("text", text.clone())),
            ("scrollDescriptionIntoView", [text @ Value::Text(_)]) => Goal::Seen(by("description", text.clone())),
            (
                "getChildByText",
                [Value::Built(of), text @ Value::Text(_)] | [Value::Built(of), text @ Value::Text(_), Value::Bool(_)],
            ) => Goal::Child { of, with: by("text", text.clone()) },
            (
                "getChildByDescription",
                [Value::Built(of), text @ Value::Text(_)] | [Value::Built(of), text @ Value::Text(_), Value::Bool(_)],
            ) => Goal::Child { of, with: by("description", text.clone()) },
            ("scrollForward" | "flingForward", _) => Goal::Moved { is_forward: true, to_the_end: false },
            ("scrollBackward" | "flingBackward", _) => Goal::Moved { is_forward: false, to_the_end: false },
            ("scrollToEnd" | "flingToEnd", [Value::Number(count), ..]) => {
                at_most = usize::try_from(*count).ok();
                Goal::Moved { is_forward: true, to_the_end: true }
            }
            ("scrollToBeginning" | "flingToBeginning", [Value::Number(count), ..]) => {
                at_most = usize::try_from(*count).ok();
                Goal::Moved { is_forward: false, to_the_end: true }
            }
            _ => return Err(Failure::selector(format!("`{name}()` of UiScrollable does not take {arguments:?}"))),
        });
    }
    let goal = goal.ok_or_else(|| Failure::selector("a UiScrollable has to say what to scroll to"))?;
    Ok(Some(Scroll { list, is_horizontal, at_most, goal }))
}

/// Whether a finger can move it.
pub fn is_scrollable(node: &Node) -> bool {
    node.is("scrollable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::tests::tree;

    fn app() -> Tree {
        tree(&[
            (0, "List", &[("class", "List"), ("scrollable", "true"), ("index", "0")]),
            (1, "Row", &[("class", "Row"), ("index", "0")]),
            (2, "Text", &[("class", "Text"), ("text", "Milk"), ("resource-id", "app:id/name"), ("index", "0")]),
            (2, "Button", &[("class", "Button"), ("content-desc", "Remove Milk"), ("clickable", "true"), ("index", "1")]),
            (1, "Row", &[("class", "Row"), ("index", "1")]),
            (2, "Text", &[("class", "Text"), ("text", "Rye bread"), ("resource-id", "app:id/name"), ("index", "0")]),
            (2, "Button", &[("class", "Button"), ("content-desc", "Remove Rye bread"), ("clickable", "true"), ("index", "1")]),
        ])
    }

    fn found(text: &str) -> Vec<usize> {
        find(&app(), &read(text).unwrap()[0], 0).unwrap()
    }

    #[test]
    fn finds_what_a_selector_says() {
        assert_eq!(found(r#"new UiSelector().text("Milk")"#), [2]);
        assert_eq!(found(r#"new UiSelector().textContains("BREAD").className("Text")"#), [5]);
        assert_eq!(found(r#"new UiSelector().textMatches("(?i)m.lk")"#), [2]);
        assert_eq!(found(r#"new UiSelector().textMatches("Mil")"#), [0usize; 0]);
        assert_eq!(found(r#"new UiSelector().resourceId("app:id/name").instance(1)"#), [5]);
        assert_eq!(found(r#"new UiSelector().className("Row").index(1).childSelector(new UiSelector().clickable(true))"#), [6]);
        assert_eq!(found(r#"new UiSelector().text("Milk").fromParent(new UiSelector().className("Button"))"#), [3]);
        assert_eq!(found(r#"new UiSelector().descriptionStartsWith("remove").clickable(true)"#), [3, 6]);
        assert_eq!(found(r#"UiSelector().scrollable(true)"#), [0]);
    }

    #[test]
    fn reads_how_to_scroll() {
        let text = r#"new UiScrollable(new UiSelector().scrollable(true).instance(0)).setMaxSearchSwipes(5).scrollIntoView(new UiSelector().text("a \"b\"").instance(0));"#;
        let built = read(text).unwrap();
        let scroll = scroll(&built[0]).unwrap().unwrap();
        assert_eq!((scroll.at_most, scroll.is_horizontal), (Some(5), false));
        let Goal::Seen(wanted) = scroll.goal else { panic!("{:?}", scroll.goal) };
        assert_eq!(wanted.calls[0].1, [Value::Text("a \"b\"".to_owned())]);
    }

    #[test]
    fn says_what_is_wrong() {
        for text in ["", "new UiSelector(", r#"new UiSelector().text("a"#, "new UiSelector().text(1) x"] {
            assert!(read(text).is_err(), "{text}");
        }
        assert!(find(&app(), &read("new UiSelector().colour(1)").unwrap()[0], 0).is_err());
    }
}
