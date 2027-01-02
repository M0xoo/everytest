//! What is on the screen of an app, as its accessibility tree tells it, and finding things there.

use crate::matching::matching;
use everytest_plugin_sdk::{Pattern, PluginError, Result, Selected};
use serde_json::Value;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Area {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Area {
    pub fn middle(&self) -> Point {
        Point { x: f64::midpoint(self.left, self.right), y: f64::midpoint(self.top, self.bottom) }
    }

    pub fn has(&self, point: Point) -> bool {
        (self.left..self.right).contains(&point.x) && (self.top..self.bottom).contains(&point.y)
    }

    /// A place in it, as parts of its sides.
    pub fn at(&self, x: f64, y: f64) -> Point {
        Point { x: self.left + (self.right - self.left) * x, y: self.top + (self.bottom - self.top) * y }
    }

    pub fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
}

/// One element. What it does not say is empty.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Element {
    /// The element around it, which comes before it.
    pub parent: Option<usize>,
    /// Counted from the frontmost one.
    pub window: usize,
    /// By the names of ARIA; empty for what only holds others.
    pub role: String,
    /// The text it shows.
    pub text: String,
    /// What it is called for those who do not see it.
    pub label: String,
    pub placeholder: String,
    pub id: String,
    pub area: Area,
    /// Where all of it is, if `area` is only the part in sight.
    pub whole: Option<Area>,
    pub is_visible: bool,
    pub is_enabled: bool,
    pub is_checked: Option<bool>,
    pub is_selected: bool,
    pub is_focused: bool,
    pub is_editable: bool,
    /// Whether it hides what is typed.
    pub is_secret: bool,
    pub is_scrollable: bool,
    /// The CSS selectors that fit it, of those the driver was asked about.
    pub css: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Screen {
    /// Grows whenever something happens there.
    pub changes: u64,
    /// The app in front, for reports.
    pub title: String,
    pub elements: Vec<Element>,
    /// Where each window is, the frontmost first.
    pub windows: Vec<Area>,
    /// Which of them is the keyboard, while there is one.
    pub keyboard: Option<usize>,
    /// How large it is, where elements can be outside of it.
    pub size: Option<Point>,
    /// Whether the first of those that are alike is meant, instead of the one that can be pressed.
    pub in_order: bool,
    /// What there is but did not say what is in it, for reports.
    pub silent: Vec<String>,
}

impl Screen {
    /// From one end to the other. A list goes on where nobody sees it, but the screen does not.
    pub fn whole(&self) -> Option<Area> {
        if let Some(Point { x: right, y: bottom }) = self.size {
            return Some(Area { left: 0.0, top: 0.0, right, bottom });
        }
        let seen = |element: &&Element| element.is_visible && !element.area.is_empty();
        let areas = || self.elements.iter().filter(seen).map(|element| element.area);
        let far = |side: fn(&Area) -> f64| areas().map(|area| side(&area)).max_by(f64::total_cmp);
        Some(Area { left: 0.0, top: 0.0, right: far(|area| area.right)?, bottom: far(|area| area.bottom)? })
    }

    fn is_within(&self, mut element: usize, outer: usize) -> bool {
        while let Some(parent) = self.elements[element].parent {
            if parent == outer {
                return true;
            }
            element = parent;
        }
        false
    }

    /// What keys go to. Every window has a focus of its own, and the system's buttons can have one too.
    pub fn focused(&self) -> Option<&Element> {
        let mut focused = self.elements.iter().filter(|element| element.is_focused);
        focused.clone().find(|element| element.is_editable).or_else(|| focused.next())
    }

    pub fn around(&self, element: usize) -> impl Iterator<Item = usize> {
        std::iter::successors(self.elements[element].parent, |element| self.elements[*element].parent)
    }

    fn texts_within(&self, outer: usize) -> Vec<&str> {
        let inner = (outer + 1..self.elements.len()).take_while(|element| self.is_within(*element, outer));
        inner.map(|element| self.elements[element].shown()).filter(|text| !text.is_empty()).collect()
    }

    /// What it says, itself or through what is in it.
    pub fn text_of(&self, element: usize) -> String {
        let Element { text, label, .. } = &self.elements[element];
        if !text.is_empty() {
            return text.clone();
        }
        let has_text = |inner: usize| !self.elements[inner].text.is_empty();
        // What is written there comes before what it is called, but not what the pictures in it are called.
        let is_written = (element + 1..self.elements.len()).take_while(|inner| self.is_within(*inner, element)).any(has_text);
        if is_written || label.is_empty() { self.texts_within(element).join(" ") } else { label.clone() }
    }

    /// What it is called.
    pub fn name_of(&self, element: usize) -> String {
        /// Those that are called what is written on them.
        const NAMED_BY_CONTENT: &[&str] =
            &["button", "checkbox", "heading", "link", "menuitem", "option", "radio", "switch", "tab", "text"];
        let Element { role, label, placeholder, is_editable, .. } = &self.elements[element];
        match (label.is_empty(), is_editable) {
            (false, _) => label.clone(),
            (true, true) => placeholder.clone(),
            (true, false) if NAMED_BY_CONTENT.contains(&&**role) => self.text_of(element),
            (true, false) => self.elements[element].text.clone(),
        }
    }

    /// The window in front of its own that has that point.
    pub fn covering(&self, element: usize, point: Point) -> Option<usize> {
        self.windows.iter().take(self.elements[element].window).position(|window| window.has(point))
    }

    /// What of an area a finger can move on while the keyboard is there.
    pub fn above_keyboard(&self, area: Area) -> Area {
        let keyboard = self.keyboard.map(|window| self.windows[window].top);
        Area { bottom: keyboard.filter(|top| *top > area.top).map_or(area.bottom, |top| top.min(area.bottom)), ..area }
    }

    pub fn describe(&self, element: usize) -> String {
        let Element { role, id, is_visible, is_enabled, is_checked, is_selected, is_focused, .. } = &self.elements[element];
        let name = self.name_of(element);
        let mut text = if role.is_empty() { "element".to_owned() } else { role.clone() };
        if !name.is_empty() {
            text += &format!(" {name:?}");
        } else if !id.is_empty() {
            text += &format!(" #{id}");
        }
        let states = [
            (!is_visible, "out of sight"),
            (!is_enabled, "disabled"),
            (*is_checked == Some(true), "checked"),
            (*is_selected, "selected"),
            (*is_focused, "focused"),
        ];
        for (_, state) in states.iter().filter(|(applies, _)| *applies) {
            text += &format!(" [{state}]");
        }
        text
    }

    /// What there is to see, one line each, for the report of a failure.
    pub fn outline(&self) -> Vec<String> {
        self.lines().into_iter().map(|(line, _)| line).collect()
    }

    /// The same with where it is: left, top, width and height.
    pub fn lines(&self) -> Vec<(String, Option<[f64; 4]>)> {
        let mut depths = vec![0; self.elements.len()];
        let mut lines = Vec::new();
        for (index, element) in self.elements.iter().enumerate() {
            let depth = element.parent.map_or(0, |parent| depths[parent]);
            // The text of a button is said once, by the button.
            let named = self.around(index).find(|outer| !self.elements[*outer].role.is_empty());
            let is_said = named.is_some_and(|outer| {
                !matches!(&*self.elements[outer].role, "" | "list" | "group")
                    && element.role == "text"
                    && self.name_of(outer).contains(element.shown())
            });
            let says_something = !element.role.is_empty() || !element.shown().is_empty();
            let is_shown = element.is_visible && says_something && !is_said;
            depths[index] = depth + usize::from(is_shown);
            if is_shown {
                let value =
                    if element.is_editable && !element.text.is_empty() { format!(": {:?}", element.text) } else { String::new() };
                let Area { left, top, right, bottom } = element.area;
                let area = [left, top, right - left, bottom - top];
                lines.push((format!("{}{}{value}", "  ".repeat(depth), self.describe(index)), Some(area)));
            }
        }
        lines.extend(self.silent.iter().map(|line| (line.clone(), None)));
        lines
    }
}

impl Element {
    /// The words on it. Some toolkits only ever give a label.
    pub fn shown(&self) -> &str {
        if self.text.is_empty() { &self.label } else { &self.text }
    }
}

/// Whether a text is meant: by a part of it in any case, unless it has to be exact.
fn is_meant(pattern: &Pattern, text: &str) -> bool {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match pattern {
        Pattern::Text { is_exact: true, .. } => pattern.is_all_of(&text),
        _ => !pattern.find(&text).is_empty(),
    }
}

fn pattern(selected: &Selected, at: usize) -> Result<Pattern> {
    let options = selected.args.get(at + 1).unwrap_or(&Value::Null);
    Pattern::parse(selected.args.get(at).unwrap_or(&Value::Null), options["exact"] == true)
}

/// The elements a test selected, each step looking inside what the one before found.
pub fn find(screen: &Screen, target: &[Selected]) -> Result<Vec<usize>> {
    let mut found: Option<Vec<usize>> = None;
    for step in target {
        let known = found.take();
        let options = step.args.last().unwrap_or(&Value::Null);
        let search = |fits: &dyn Fn(usize) -> bool| -> Vec<usize> {
            let is_inside =
                |element: usize| known.as_ref().is_none_or(|known| known.iter().any(|outer| screen.is_within(element, *outer)));
            (0..screen.elements.len()).filter(|element| fits(*element) && is_inside(*element)).collect()
        };
        let element = |index: usize| &screen.elements[index];
        found = Some(match &*step.name {
            "matching" => matching(screen, step.args.first().unwrap_or(&Value::Null))?.into_iter().take(1).collect(),
            "getByText" => {
                let wanted = pattern(step, 0)?;
                search(&|index| is_meant(&wanted, element(index).shown()))
            }
            "getByLabel" => {
                let wanted = pattern(step, 0)?;
                let labelled = search(&|index| is_meant(&wanted, &element(index).label));
                let is_caption = |index: usize| {
                    let is_named_so =
                        |other: &usize| element(*other).role != "text" && element(*other).label == element(index).label;
                    element(index).role == "text" && labelled.iter().any(is_named_so)
                };
                labelled.iter().copied().filter(|index| !is_caption(*index)).collect()
            }
            "getByPlaceholder" => {
                let wanted = pattern(step, 0)?;
                search(&|index| is_meant(&wanted, &element(index).placeholder))
            }
            "getByTestId" => {
                let wanted = Pattern::parse(step.args.first().unwrap_or(&Value::Null), true)?;
                let is_it =
                    |id: &str| wanted.is_all_of(id) || id.rsplit_once('/').is_some_and(|(_, name)| wanted.is_all_of(name));
                search(&|index| !element(index).id.is_empty() && is_it(&element(index).id))
            }
            "getByRole" => {
                let role =
                    step.args.first().and_then(Value::as_str).ok_or_else(|| PluginError::invalid("getByRole() needs a role"))?;
                let is_exact = options["exact"] == true;
                let name = options.get("name").map(|name| Pattern::parse(name, is_exact)).transpose()?;
                let is_like = |option: &str, is: bool| options[option].as_bool().is_none_or(|wanted| wanted == is);
                search(&|index| {
                    let element = element(index);
                    element.role == role
                        && is_like("checked", element.is_checked == Some(true))
                        && is_like("selected", element.is_selected)
                        && is_like("disabled", !element.is_enabled)
                        && name.as_ref().is_none_or(|name| is_meant(name, &screen.name_of(index)))
                })
            }
            narrowing => {
                let known = known.unwrap_or_else(|| (0..screen.elements.len()).collect());
                let count = known.len();
                let at = match narrowing {
                    "first" => 0,
                    "last" => -1,
                    "nth" => {
                        step.args.first().and_then(Value::as_i64).ok_or_else(|| PluginError::invalid("nth() needs a number"))?
                    }
                    "filter" => {
                        let text = |name: &str| options.get(name).map(|text| Pattern::parse(text, false)).transpose();
                        let (has, lacks) = (text("hasText")?, text("hasNotText")?);
                        let says = |element: usize, wanted: &Pattern| is_meant(wanted, &screen.text_of(element));
                        let fits = |element: &usize| {
                            has.as_ref().is_none_or(|wanted| says(*element, wanted))
                                && lacks.as_ref().is_none_or(|wanted| !says(*element, wanted))
                        };
                        found = Some(known.into_iter().filter(fits).collect());
                        continue;
                    }
                    other => return Err(PluginError::unsupported(other)),
                };
                let at = usize::try_from(at).ok().or_else(|| count.checked_sub(usize::try_from(at.unsigned_abs()).ok()?));
                at.and_then(|at| known.get(at).copied()).into_iter().collect()
            }
        });
    }
    Ok(found.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn screen() -> Screen {
        let element = |parent, role: &str, text: &str| Element {
            parent,
            role: role.into(),
            text: text.into(),
            is_visible: true,
            is_enabled: true,
            ..Element::default()
        };
        let mut elements = vec![
            element(None, "", ""),
            element(Some(0), "button", ""),
            element(Some(1), "text", "Save  all"),
            element(Some(0), "button", "Save"),
            element(Some(0), "textbox", "me"),
        ];
        elements[1].id = "app:id/save".into();
        elements[4].placeholder = "Your name".into();
        elements[4].is_editable = true;
        Screen { elements, ..Screen::default() }
    }

    fn found(target: &[(&str, Value)]) -> Vec<usize> {
        let selected = |(name, args): &(&str, Value)| Selected {
            name: (*name).to_owned(),
            args: args.as_array().cloned().unwrap_or_default(),
        };
        find(&screen(), &target.iter().map(selected).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn a_screen_ends_where_nothing_can_be_seen_any_more() {
        let element = |window, top, bottom, is_visible| Element {
            window,
            area: Area { left: 0.0, top, right: 540.0, bottom },
            is_visible,
            ..Element::default()
        };
        // The bars of the system are in front of the app, and rows of its list are further down.
        let elements = vec![
            element(0, 1137.0, 1200.0, true),
            element(1, 0.0, 128.0, true),
            element(2, 0.0, 1200.0, true),
            element(2, 2900.0, 3000.0, false),
        ];
        let whole = Area { left: 0.0, top: 0.0, right: 540.0, bottom: 1200.0 };
        assert_eq!(Screen { elements, ..Screen::default() }.whole(), Some(whole));
        assert_eq!(Screen::default().whole(), None);
    }

    #[test]
    fn finds_by_what_elements_say() {
        assert_eq!(found(&[("getByText", json!(["save"]))]), [2, 3]);
        assert_eq!(found(&[("getByText", json!(["Save", { "exact": true }]))]), [3]);
        assert_eq!(found(&[("getByText", json!(["save all"]))]), [2]);
        assert_eq!(found(&[("getByRole", json!(["button", { "name": "Save all" }]))]), [1]);
        assert_eq!(found(&[("getByRole", json!(["button"])), ("last", json!([]))]), [3]);
        assert_eq!(found(&[("getByRole", json!(["button"])), ("nth", json!([-2]))]), [1]);
        assert_eq!(found(&[("getByRole", json!(["button"])), ("getByText", json!(["save"]))]), [2]);
        assert_eq!(found(&[("getByRole", json!(["textbox", { "name": "your name" }]))]), [4]);
        assert_eq!(found(&[("getByTestId", json!(["save"]))]), [1]);
        assert_eq!(found(&[("getByRole", json!(["button"])), ("filter", json!([{ "hasText": "all" }]))]), [1]);
    }

    #[test]
    fn a_label_is_that_of_the_field_and_not_its_caption() {
        let element = |role: &str, label: &str| Element { role: role.into(), label: label.into(), ..Element::default() };
        let elements = vec![element("text", "Host"), element("textbox", "Host"), element("text", "Hosts nearby")];
        let screen = Screen { elements, ..Screen::default() };
        let found = |label: &str| {
            find(&screen, &[Selected { name: "getByLabel".into(), args: vec![json!(label), json!({ "exact": true })] }]).unwrap()
        };
        assert_eq!(found("Host"), [1]);
        assert_eq!(found("Hosts nearby"), [2]);
    }

    #[test]
    fn sends_keys_to_the_field_and_not_to_the_button_before_it() {
        let mut screen = screen();
        assert!(screen.focused().is_none());
        screen.elements[3].is_focused = true;
        assert_eq!(screen.focused().unwrap().text, "Save");
        screen.elements[4].is_focused = true;
        assert_eq!(screen.focused().unwrap().text, "me");
    }

    #[test]
    fn says_the_text_of_a_button_once() {
        assert_eq!(screen().outline(), ["button \"Save  all\"", "button \"Save\"", "textbox \"Your name\": \"me\""]);
        let silent = Screen { silent: vec!["the window \"Search\" does not answer".into()], ..Screen::default() };
        assert_eq!(silent.outline(), silent.silent);
    }
}
