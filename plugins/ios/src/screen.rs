//! What the helper tells, as the elements tests look for.

use everytest_app_sdk::{Area, Element, Point, Screen};
use serde_json::Value;

/// Those of `XCUIElement.ElementType` that mean something here.
mod kind {
    pub const OTHER: u64 = 1;
    pub const WINDOW: u64 = 4;
    pub const ALERT: u64 = 7;
    pub const BUTTON: u64 = 9;
    pub const KEYBOARD: u64 = 19;
    pub const STATUS_BAR: u64 = 25;
    pub const TABLE: u64 = 26;
    pub const COLLECTION: u64 = 32;
    pub const SWITCH: u64 = 40;
    pub const TOGGLE: u64 = 41;
    pub const SEARCH_FIELD: u64 = 45;
    pub const SCROLL_VIEW: u64 = 46;
    pub const SCROLL_BAR: u64 = 47;
    pub const TEXT: u64 = 48;
    pub const TEXT_FIELD: u64 = 49;
    pub const SECURE_TEXT_FIELD: u64 = 50;
    pub const TEXT_VIEW: u64 = 52;
    pub const WEB_VIEW: u64 = 58;
}

/// Those of `UIAccessibilityTraits`.
mod traits {
    pub const LINK: u64 = 1 << 1;
    pub const SELECTED: u64 = 1 << 3;
    pub const DISABLED: u64 = 1 << 8;
    pub const ADJUSTABLE: u64 = 1 << 12;
    pub const HEADER: u64 = 1 << 16;
}

/// Which elements of a screen are on a web page, with the part of each that is in sight.
pub type OnAPage = Vec<(usize, Area)>;

pub fn screen(told: &Value) -> (Screen, OnAPage) {
    let mut screen = Screen { changes: told["changes"].as_u64().unwrap_or_default(), ..Screen::default() };
    let root = &told["root"];
    root["label"].as_str().unwrap_or_default().trim().clone_into(&mut screen.title);
    // What is further down in a list lies beyond it.
    screen.size = Some(area(root)).filter(|area| !area.is_empty()).map(|area| Point { x: area.right, y: area.bottom });
    // The keyboard is the only thing that is in front of the app and not a part of it.
    if let Some(keyboard) = keyboard(root) {
        screen.windows.push(keyboard);
        screen.keyboard = Some(0);
    }
    screen.windows.push(area(root));
    let window = screen.windows.len() - 1;
    let mut on_a_page = OnAPage::new();
    add(root, window, None, area(root), &mut screen.elements, &mut on_a_page);
    (screen, on_a_page)
}

/// The middle of each button of a question on the screen, in the order they come. The system's own have no title.
pub fn buttons_of_alert(root: &Value) -> Vec<Point> {
    fn alert(told: &Value) -> Option<&Value> {
        if told["type"] == kind::ALERT { Some(told) } else { children(told).find_map(alert) }
    }
    fn buttons(told: &Value, found: &mut Vec<Point>) {
        if told["type"] == kind::BUTTON {
            found.push(area(told).middle());
        }
        children(told).for_each(|child| buttons(child, found));
    }
    let mut found = Vec::new();
    if root["label"].as_str().is_none_or(|title| title.trim().is_empty()) {
        alert(root).into_iter().for_each(|alert| buttons(alert, &mut found));
    }
    found
}

/// Whether the system asks if an app may send notifications.
pub fn asks_for_notifications(root: &Value) -> bool {
    fn says(told: &Value) -> bool {
        told["label"].as_str().is_some_and(|label| label.contains("Would Like to Send You Notifications"))
            || children(told).any(says)
    }
    !buttons_of_alert(root).is_empty() && says(root)
}

fn children(told: &Value) -> impl Iterator<Item = &Value> {
    told["children"].as_array().into_iter().flatten()
}

fn area(told: &Value) -> Area {
    let at = |index: usize| told["box"][index].as_f64().unwrap_or_default();
    Area { left: at(0), top: at(1), right: at(2), bottom: at(3) }
}

fn overlap(one: Area, other: Area) -> Area {
    Area {
        left: one.left.max(other.left),
        top: one.top.max(other.top),
        right: one.right.min(other.right),
        bottom: one.bottom.min(other.bottom),
    }
}

/// Those of scroll views come as something that can be adjusted.
fn is_scroll_bar(told: &Value, kind: u64, traits: u64) -> bool {
    let is_share = told["value"].as_str().is_some_and(|value| value.ends_with('%'));
    kind == kind::OTHER && traits & traits::ADJUSTABLE != 0 && is_share && told["id"].is_null()
}

fn is_keyboard(told: &Value) -> bool {
    told["type"] == kind::KEYBOARD || told["id"] == "inputView"
}

/// The windows that are only there for the keyboard, with the keys around it.
fn is_for_keyboard(window: &Value) -> bool {
    window["type"] == kind::WINDOW && keyboard(window).is_some()
}

fn keyboard(told: &Value) -> Option<Area> {
    if is_keyboard(told) {
        return Some(area(told)).filter(|area| !area.is_empty());
    }
    children(told).filter_map(keyboard).reduce(|one, other| Area {
        left: one.left.min(other.left),
        top: one.top.min(other.top),
        right: one.right.max(other.right),
        bottom: one.bottom.max(other.bottom),
    })
}

fn has_text_within(told: &Value) -> bool {
    children(told).any(|child| child["type"] == kind::TEXT || has_text_within(child))
}

/// The names of ARIA for what iOS calls its elements.
fn role(kind: u64, traits: u64) -> &'static str {
    if traits & traits::HEADER != 0 {
        return "heading";
    }
    match kind {
        kind::ALERT | 5 | 8 | 18 => "dialog",
        _ if traits & traits::LINK != 0 => "link",
        9 | 13 | 14 | 16 | 17 | 44 => "button",
        10 => "radio",
        11 => "radiogroup",
        12 => "checkbox",
        15 => "combobox",
        21 => "navigation",
        22 | 23 | 37 => "tablist",
        24 => "toolbar",
        kind::TABLE | kind::COLLECTION => "list",
        27 | 75 => "listitem",
        33 | 39 => "slider",
        35 | 36 => "progressbar",
        kind::SWITCH | kind::TOGGLE => "switch",
        42 => "link",
        43 => "img",
        kind::SEARCH_FIELD => "searchbox",
        kind::TEXT => "text",
        kind::TEXT_FIELD | kind::SECURE_TEXT_FIELD | kind::TEXT_VIEW => "textbox",
        53 => "menu",
        54 => "menuitem",
        _ => "",
    }
}

fn add(told: &Value, window: usize, parent: Option<usize>, shown: Area, elements: &mut Vec<Element>, on_a_page: &mut OnAPage) {
    let kind = told["type"].as_u64().unwrap_or_default();
    let traits = told["traits"].as_u64().unwrap_or_default();
    if is_for_keyboard(told) || matches!(kind, kind::STATUS_BAR | kind::SCROLL_BAR) || is_scroll_bar(told, kind, traits) {
        return;
    }
    // In SwiftUI the whole row is a switch, but only the one inside it reacts.
    let knob = children(told).find(|child| child["type"] == kind && kind == kind::SWITCH);
    let text = |name: &str| told[name].as_str().unwrap_or_default().to_owned();
    let is_editable = matches!(kind, kind::SEARCH_FIELD | kind::TEXT_FIELD | kind::SECURE_TEXT_FIELD | kind::TEXT_VIEW)
        && traits & traits::HEADER == 0;
    let is_scrollable = matches!(kind, kind::TABLE | kind::COLLECTION | kind::SCROLL_VIEW | kind::WEB_VIEW);
    let (label, placeholder) = (text("label"), text("hint"));
    let value = text("value");
    let area = area(knob.unwrap_or(told));
    let seen = overlap(area, shown);
    // Buttons, rows and questions are called what is written on them, and that is an element of its own.
    let says_itself = !has_text_within(told);
    let index = elements.len();
    elements.push(Element {
        parent,
        window,
        role: role(kind, traits).to_owned(),
        text: match () {
            // An empty field has its placeholder for a value.
            () if is_editable && value == placeholder => String::new(),
            () if is_editable => value.clone(),
            () if says_itself => label.clone(),
            () => String::new(),
        },
        label,
        placeholder,
        id: text("id"),
        area: if seen.is_empty() { area } else { seen },
        whole: (seen != area).then_some(area),
        is_visible: !seen.is_empty(),
        is_enabled: traits & traits::DISABLED == 0,
        is_checked: matches!(kind, kind::SWITCH | kind::TOGGLE).then_some(value == "1"),
        is_selected: traits & traits::SELECTED != 0,
        is_focused: told["focus"] == true,
        is_editable,
        is_secret: kind == kind::SECURE_TEXT_FIELD,
        is_scrollable,
        ..Element::default()
    });
    if kind == kind::WEB_VIEW || parent.is_some_and(|parent| on_a_page.iter().any(|(index, _)| *index == parent)) {
        on_a_page.push((index, seen));
    }
    let shown = if is_scrollable || kind == kind::WINDOW { seen } else { shown };
    for child in children(told).filter(|child| knob != Some(*child)) {
        add(child, window, Some(index), shown, elements, on_a_page);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn knows_who_asks_for_notifications() {
        let asks = |title: &str, label: &str| {
            let button =
                |label: &str, left: i32| json!({ "type": kind::BUTTON, "label": label, "box": [left, 50, left + 40, 70] });
            let alert = json!({ "type": kind::ALERT, "label": label, "box": [0, 0, 100, 100],
                "children": [button("Don’t Allow", 0), button("Allow", 50)] });
            asks_for_notifications(&json!({ "type": 2, "label": title, "box": [0, 0, 100, 200], "children": [alert] }))
        };
        assert!(asks(" ", "“Effects” Would Like to Send You Notifications"));
        assert!(!asks(" ", "“Effects” Would Like to Access the Camera"));
        assert!(!asks("Effects", "“Effects” Would Like to Send You Notifications"), "an alert of the app's own");
    }

    #[test]
    fn knows_what_is_out_of_sight_and_what_the_keyboard_covers() {
        let row = |top: i32, label: &str| {
            json!({ "type": 9, "traits": 1, "label": label, "box": [0, top, 100, top + 40],
                "children": [{ "type": 48, "traits": 0x40, "label": label, "box": [10, top, 90, top + 40] }] })
        };
        let list = json!({ "type": 32, "traits": 0, "box": [0, 0, 100, 200], "children": [row(20, "General"), row(180, "Camera"), row(300, "Privacy")] });
        let field = json!({ "type": 49, "traits": 0, "label": "Name", "hint": "Your name", "value": "Your name", "box": [0, 0, 100, 20] });
        let keyboard = json!({ "type": 4, "box": [0, 0, 100, 200], "children":
            [{ "type": 19, "box": [0, 150, 100, 200], "children": [{ "type": 20, "label": "q" }] }] });
        let page = json!({ "type": 58, "traits": 0, "box": [0, 120, 100, 200], "children": [row(130, "To the basket")] });
        let told = json!({ "changes": 3, "root": { "type": 2, "traits": 0, "label": "Settings", "box": [0, 0, 100, 200],
            "children": [list, field, page, keyboard] } });
        let (screen, on_a_page) = screen(&told);
        let of_page = |(index, _): &(usize, Area)| screen.elements[*index].label.clone();
        assert_eq!(on_a_page.iter().map(of_page).collect::<Vec<_>>(), ["", "To the basket", "To the basket"]);
        let by_text = |text: &str| screen.elements.iter().find(|element| element.text == text).unwrap();
        assert_eq!(by_text("General").role, "text");
        assert!(by_text("General").is_visible);
        assert!(!by_text("Privacy").is_visible);
        assert_eq!(by_text("General").whole, None);
        assert_eq!(by_text("Camera").area.bottom, 200.0);
        assert_eq!(by_text("Camera").whole.unwrap().bottom, 220.0);
        assert_eq!(screen.whole(), Some(Area { left: 0.0, top: 0.0, right: 100.0, bottom: 200.0 }));
        assert!(screen.elements.iter().any(|element| element.role == "textbox" && element.text.is_empty()));
        assert_eq!(screen.windows.len(), 2);
        assert_eq!(screen.keyboard, Some(0));
        assert!(screen.elements.iter().all(|element| element.label != "q"));
    }
}
