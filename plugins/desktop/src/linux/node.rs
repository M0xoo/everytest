//! What apps tell about their elements, and what those can do by themselves.

use std::collections::HashMap;

use everytest_app_sdk::Area;
use everytest_plugin_sdk::Result;

use super::{
    bus::{Answer, Bus, Call, Object, Value},
    home::REGISTRY,
};

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const ACTION: &str = "org.a11y.atspi.Action";
const APPLICATION: &str = "org.a11y.atspi.Application";
const COMPONENT: &str = "org.a11y.atspi.Component";
const EDITABLE: &str = "org.a11y.atspi.EditableText";
const TEXT: &str = "org.a11y.atspi.Text";
const VALUE: &str = "org.a11y.atspi.Value";
const ROOT: &str = "/org/a11y/atspi/accessible/root";
/// Deeper than any app goes that has no mistake in what it tells.
const DEEPEST: usize = 100;
/// Where a list has more than this, only what can be seen is asked for.
const MOST_CHILDREN: usize = 1000;

/// The kinds of elements, by the numbers of AT-SPI.
pub mod role {
    pub const ALERT: u32 = 2;
    pub const CHECK_BOX: u32 = 7;
    pub const CHECK_MENU_ITEM: u32 = 8;
    pub const COLUMN_HEADER: u32 = 10;
    pub const COMBO_BOX: u32 = 11;
    pub const DIALOG: u32 = 16;
    pub const FILE_CHOOSER: u32 = 19;
    pub const FRAME: u32 = 23;
    pub const ICON: u32 = 26;
    pub const IMAGE: u32 = 27;
    pub const LABEL: u32 = 29;
    pub const LIST: u32 = 31;
    pub const LIST_ITEM: u32 = 32;
    pub const MENU: u32 = 33;
    pub const MENU_BAR: u32 = 34;
    pub const MENU_ITEM: u32 = 35;
    pub const PAGE_TAB: u32 = 37;
    pub const PAGE_TAB_LIST: u32 = 38;
    pub const PASSWORD: u32 = 40;
    pub const POPUP_MENU: u32 = 41;
    pub const PROGRESS_BAR: u32 = 42;
    pub const BUTTON: u32 = 43;
    pub const RADIO_BUTTON: u32 = 44;
    pub const RADIO_MENU_ITEM: u32 = 45;
    pub const ROW_HEADER: u32 = 47;
    pub const SCROLL_BAR: u32 = 48;
    pub const SCROLL_PANE: u32 = 49;
    pub const SLIDER: u32 = 51;
    pub const SPIN_BUTTON: u32 = 52;
    pub const STATUS_BAR: u32 = 54;
    pub const TABLE: u32 = 55;
    pub const TABLE_CELL: u32 = 56;
    pub const TABLE_COLUMN_HEADER: u32 = 57;
    pub const TABLE_ROW_HEADER: u32 = 58;
    pub const TERMINAL: u32 = 60;
    pub const TEXT: u32 = 61;
    pub const TOGGLE_BUTTON: u32 = 62;
    pub const TOOL_BAR: u32 = 63;
    pub const TOOL_TIP: u32 = 64;
    pub const TREE: u32 = 65;
    pub const TREE_TABLE: u32 = 66;
    pub const WINDOW: u32 = 69;
    pub const PARAGRAPH: u32 = 73;
    pub const ENTRY: u32 = 79;
    pub const HEADING: u32 = 83;
    pub const SECTION: u32 = 85;
    pub const LINK: u32 = 88;
    pub const TABLE_ROW: u32 = 90;
    pub const TREE_ITEM: u32 = 91;
    pub const DOCUMENT_WEB: u32 = 95;
    pub const LIST_BOX: u32 = 98;
    pub const NOTIFICATION: u32 = 101;
    pub const STATIC: u32 = 116;
    pub const BUTTON_MENU: u32 = 129;
    pub const SWITCH: u32 = 130;
}

/// What holds for an element, by the numbers of AT-SPI.
pub mod state {
    pub const CHECKED: u32 = 4;
    pub const EDITABLE: u32 = 7;
    pub const ENABLED: u32 = 8;
    pub const FOCUSABLE: u32 = 11;
    pub const FOCUSED: u32 = 12;
    pub const MODAL: u32 = 16;
    pub const PRESSED: u32 = 20;
    pub const SELECTED: u32 = 23;
    pub const SENSITIVE: u32 = 24;
    pub const SHOWING: u32 = 25;
    pub const READ_ONLY: u32 = 43;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toolkit {
    /// It only knows places inside of a window.
    Gtk4,
    /// Its answers have no attributes.
    Qt,
    Other,
}

/// An element as it was when the app was looked at.
#[derive(Debug, Clone)]
pub struct Node {
    pub object: Object,
    pub toolkit: Toolkit,
    pub role: u32,
    states: u64,
    pub name: String,
    pub id: String,
    pub hint: String,
    pub is_web: bool,
    /// Whether it lies above the window it belongs to. Only GTK 4 has to be asked for that.
    pub is_popup: bool,
    pub area: Area,
    pub text: Option<String>,
    pub number: Option<f64>,
    pub children: Vec<usize>,
}

impl Node {
    pub fn is(&self, state: u32) -> bool {
        self.states >> state & 1 == 1
    }

    /// Menus and lists that are closed, whose entries may say of themselves that they can be seen.
    fn hides_what_is_in_it(&self) -> bool {
        matches!(self.role, role::MENU | role::POPUP_MENU | role::LIST) && !self.is(state::SHOWING)
    }
}

/// What an app shows, element by element.
#[derive(Default)]
pub struct Told {
    pub nodes: Vec<Node>,
    /// The windows of the app among them.
    pub windows: Vec<usize>,
    pub has_lost_an_app: bool,
}

fn ask<'a>(to: &'a Object, interface: &'a str, member: &'a str, values: &'a [Value<'a>]) -> Call<'a> {
    Call { to, interface, member, values }
}

const NAME: [Value<'_>; 2] = [Value::Text(ACCESSIBLE), Value::Text("Name")];
const ID: [Value<'_>; 2] = [Value::Text(ACCESSIBLE), Value::Text("AccessibleId")];
const NUMBER: [Value<'_>; 2] = [Value::Text(VALUE), Value::Text("CurrentValue")];
const TOOLKIT: [Value<'_>; 2] = [Value::Text(APPLICATION), Value::Text("ToolkitName")];
const IN_WINDOW: [Value<'_>; 1] = [Value::Count(1)];
const ON_SCREEN: [Value<'_>; 1] = [Value::Count(0)];

/// All of a text. GTK 4 takes the end literally, others only know -1.
fn text_of(object: &Object, toolkit: Toolkit) -> Call<'_> {
    const WHOLE: [Value<'_>; 2] = [Value::Int(0), Value::Int(-1)];
    const UP_TO_ANYTHING: [Value<'_>; 2] = [Value::Int(0), Value::Int(i32::MAX)];
    ask(object, TEXT, "GetText", if toolkit == Toolkit::Gtk4 { &UP_TO_ANYTHING } else { &WHOLE })
}

/// How many questions an element takes at first.
const QUESTIONS: usize = 6;

/// What it takes a first look at an element to ask for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum More {
    Area,
    /// Whether it lies above the window, which GTK 4 counts the places of its elements from all the same.
    Layer,
    Text,
    Number,
}

impl More {
    fn about(node: &Node) -> impl Iterator<Item = Self> {
        let has_number = matches!(node.role, role::SLIDER | role::SPIN_BUTTON | role::PROGRESS_BAR);
        let has_text = matches!(node.role, role::TEXT | role::ENTRY | role::TERMINAL)
            || (node.name.is_empty()
                && matches!(
                    node.role,
                    role::LABEL
                        | role::PARAGRAPH
                        | role::SECTION
                        | role::STATIC
                        | role::STATUS_BAR
                        | role::HEADING
                        | role::LIST_ITEM
                        | role::NOTIFICATION
                ));
        // Others complain in the output of the app when asked where something is that is not there.
        let has_area = node.is(state::SHOWING) || node.toolkit != Toolkit::Other;
        [(has_area, Self::Area), (node.toolkit == Toolkit::Gtk4, Self::Layer), (has_text, Self::Text), (has_number, Self::Number)]
            .into_iter()
            .filter_map(|(is_wanted, more)| is_wanted.then_some(more))
    }

    fn call(self, node: &Node) -> Call<'_> {
        match self {
            Self::Area if node.toolkit == Toolkit::Gtk4 => ask(&node.object, COMPONENT, "GetExtents", &IN_WINDOW),
            Self::Area => ask(&node.object, COMPONENT, "GetExtents", &ON_SCREEN),
            Self::Layer => ask(&node.object, COMPONENT, "GetLayer", &[]),
            Self::Text => text_of(&node.object, node.toolkit),
            Self::Number => Call::property(&node.object, &NUMBER),
        }
    }

    fn learn(self, node: &mut Node, mut answer: Answer) {
        const POPUP: u32 = 5;
        match self {
            Self::Area => node.area = answer.area().unwrap_or_default(),
            Self::Layer => node.is_popup = answer.count() == Some(POPUP),
            // Something else than text is in the place of these.
            Self::Text => node.text = answer.text().map(|text| text.replace('\u{FFFC}', "").trim_end_matches('\n').to_owned()),
            Self::Number => node.number = answer.any_number(),
        }
    }
}

#[derive(Default)]
pub struct Apps {
    /// The toolkit of each app that said it.
    known: tokio::sync::Mutex<HashMap<Object, Toolkit>>,
}

impl Apps {
    /// The apps on the bus. There are no others than the one that was started and what belongs to it.
    async fn all(&self, bus: &Bus) -> Result<Vec<(Object, Toolkit)>> {
        let root = Object::new(REGISTRY, ROOT);
        let apps = bus.ask(ask(&root, ACCESSIBLE, "GetChildren", &[])).await?.objects().unwrap_or_default();
        let mut known = self.known.lock().await;
        let new: Vec<_> = apps.iter().filter(|app| !known.contains_key(*app)).collect();
        let calls: Vec<_> = new.iter().map(|app| Call::property(app, &TOOLKIT)).collect();
        for (app, answer) in new.iter().zip(bus.ask_all(&calls).await?) {
            let toolkit = match answer.and_then(|mut answer| answer.any_text()).as_deref() {
                Some("GTK") => Toolkit::Gtk4,
                Some("Qt") => Toolkit::Qt,
                Some(_) => Toolkit::Other,
                None => continue,
            };
            known.insert((*app).clone(), toolkit);
        }
        Ok(apps.into_iter().filter_map(|app| known.get(&app).copied().map(|toolkit| (app, toolkit))).collect())
    }

    /// Asks for everything there is, level by level: whatever is on one level is asked for at once.
    pub async fn read(&self, bus: &Bus) -> Result<Told> {
        let apps = self.all(bus).await?;
        let calls: Vec<_> = apps.iter().map(|(app, _)| ask(app, ACCESSIBLE, "GetChildren", &[])).collect();
        let windows = bus.ask_all(&calls).await?;
        let mut level: Vec<(Option<usize>, Object, Toolkit)> = Vec::new();
        for ((_, toolkit), windows) in apps.iter().zip(windows) {
            let windows = windows.and_then(|mut windows| windows.objects()).unwrap_or_default();
            level.extend(windows.into_iter().map(|window| (None, window, *toolkit)));
        }
        let mut told = Told::default();
        let mut is_whole = true;
        let mut more: Vec<(usize, More)> = Vec::new();
        for _ in 0..DEEPEST {
            if level.is_empty() && more.is_empty() {
                break;
            }
            let mut calls = Vec::with_capacity(level.len() * QUESTIONS + more.len());
            for (_, object, _) in &level {
                calls.extend([
                    ask(object, ACCESSIBLE, "GetRole", &[]),
                    ask(object, ACCESSIBLE, "GetState", &[]),
                    Call::property(object, &NAME),
                    Call::property(object, &ID),
                    ask(object, ACCESSIBLE, "GetAttributes", &[]),
                    ask(object, ACCESSIBLE, "GetChildren", &[]),
                ]);
            }
            calls.extend(more.iter().map(|(node, more)| more.call(&told.nodes[*node])));
            let mut answers = bus.ask_all(&calls).await?.into_iter();
            let mut wanted = Vec::new();
            let mut next = Vec::new();
            for (parent, object, toolkit) in std::mem::take(&mut level) {
                let answers: Vec<_> = answers.by_ref().take(QUESTIONS).collect();
                let Some((node, mut children)) = understand(object, toolkit, answers) else {
                    is_whole = false;
                    continue;
                };
                let index = told.nodes.len();
                match parent {
                    Some(parent) => told.nodes[parent].children.push(index),
                    None => told.windows.push(index),
                }
                wanted.extend(More::about(&node).map(|more| (index, more)));
                if node.hides_what_is_in_it() {
                    children.clear();
                }
                if children.len() > MOST_CHILDREN {
                    children = in_sight(bus, &node, children).await?;
                }
                next.extend(children.into_iter().map(|child| (Some(index), child, toolkit)));
                told.nodes.push(node);
            }
            for ((index, more), answer) in std::mem::replace(&mut more, wanted).into_iter().zip(answers) {
                if let Some(answer) = answer {
                    more.learn(&mut told.nodes[index], answer);
                }
            }
            level = next;
        }
        self.name(bus, &mut told).await?;
        told.has_lost_an_app = !(is_whole && self.known.lock().await.len() == apps.len()) && self.forget_lost(bus).await?;
        Ok(told)
    }

    /// Whether one of the apps does not answer any more.
    async fn forget_lost(&self, bus: &Bus) -> Result<bool> {
        let mut known = self.known.lock().await;
        let apps: Vec<_> = known.keys().cloned().collect();
        let calls: Vec<_> = apps.iter().map(|app| ask(app, ACCESSIBLE, "GetChildren", &[])).collect();
        for (app, answer) in apps.iter().zip(bus.ask_all(&calls).await?) {
            if answer.is_none() {
                known.remove(app);
            }
        }
        Ok(known.len() < apps.len())
    }

    /// Some are only called by what is written on something else.
    async fn name(&self, bus: &Bus, told: &mut Told) -> Result<()> {
        const LABELLED_BY: u32 = 2;
        let is_nameless = |node: &Node| {
            node.name.is_empty()
                && matches!(
                    node.role,
                    role::MENU_ITEM
                        | role::CHECK_MENU_ITEM
                        | role::RADIO_MENU_ITEM
                        | role::TEXT
                        | role::ENTRY
                        | role::PASSWORD
                        | role::COMBO_BOX
                        | role::SLIDER
                        | role::SPIN_BUTTON
                )
        };
        let nameless: Vec<_> = (0..told.nodes.len()).filter(|index| is_nameless(&told.nodes[*index])).collect();
        let calls: Vec<_> =
            nameless.iter().map(|index| ask(&told.nodes[*index].object, ACCESSIBLE, "GetRelationSet", &[])).collect();
        let relations = bus.ask_all(&calls).await?;
        let labels: Vec<_> = nameless
            .into_iter()
            .zip(relations)
            .filter_map(|(index, answer)| {
                let relation = |answer: &mut Answer| Some((answer.count()?, answer.objects()?));
                let all = answer?.list(8, relation)?;
                let (_, labels) = all.into_iter().find(|(kind, _)| *kind == LABELLED_BY)?;
                Some((index, labels.into_iter().next()?))
            })
            .collect();
        let calls: Vec<_> = labels
            .iter()
            .flat_map(|(index, label)| [Call::property(label, &NAME), text_of(label, told.nodes[*index].toolkit)])
            .collect();
        let mut answers = bus.ask_all(&calls).await?.into_iter();
        for (index, _) in &labels {
            let name = answers.next().flatten().and_then(|mut answer| answer.any_text());
            let text = answers.next().flatten().and_then(|mut answer| answer.text());
            told.nodes[*index].name = name.filter(|name| !name.is_empty()).or(text).unwrap_or_default();
        }
        Ok(())
    }
}

fn understand(object: Object, toolkit: Toolkit, answers: Vec<Option<Answer>>) -> Option<(Node, Vec<Object>)> {
    let Ok([role, states, name, id, attributes, children]) = <[_; QUESTIONS]>::try_from(answers) else { return None };
    // One that says nothing about itself went away in the meantime.
    let role = role?.count()?;
    let states = states?.list(4, Answer::count)?;
    let states = states.iter().rev().fold(0, |all, part| all << 32 | u64::from(*part));
    let pair = |answer: &mut Answer| Some((answer.text()?, answer.text()?));
    let attributes: HashMap<_, _> =
        attributes.and_then(|mut answer| answer.list(8, pair)).unwrap_or_default().into_iter().collect();
    let attribute = |name: &str| attributes.get(name).cloned().unwrap_or_default();
    let is_web = attributes.contains_key("tag") || attributes.get("toolkit").is_some_and(|toolkit| toolkit == "WebKitGTK");
    let id = match id.and_then(|mut answer| answer.any_text()).unwrap_or_default() {
        // Web views number their elements there, and tell apart what the page calls them.
        _ if is_web => attribute("id"),
        // Qt names all that is around it as well.
        path if toolkit == Toolkit::Qt => path.rsplit('.').next().unwrap_or_default().to_owned(),
        id => id,
    };
    let node = Node {
        object,
        toolkit,
        role,
        states,
        name: name.and_then(|mut answer| answer.any_text()).unwrap_or_default(),
        id,
        hint: attribute("placeholder-text"),
        is_web,
        is_popup: false,
        area: Area::default(),
        text: None,
        number: None,
        children: Vec::new(),
    };
    Some((node, children.and_then(|mut answer| answer.objects()).unwrap_or_default()))
}

/// Of a list with very many entries, those between the first and the last one that can be seen.
async fn in_sight(bus: &Bus, list: &Node, children: Vec<Object>) -> Result<Vec<Object>> {
    let kind = if list.toolkit == Toolkit::Gtk4 { 1 } else { 0 };
    #[expect(clippy::cast_possible_truncation, reason = "it is a place on a small screen")]
    let at = |x: f64, y: f64| [Value::Int(x as i32), Value::Int(y as i32), Value::Count(kind)];
    let Area { left, top, right, bottom } = list.area;
    let corners = [at(left + 4.0, top + 4.0), at(right - 4.0, bottom.min(f64::from(super::display::SIZE.1)) - 4.0)];
    let calls: Vec<_> = corners.iter().map(|corner| ask(&list.object, COMPONENT, "GetAccessibleAtPoint", corner)).collect();
    let found = bus.ask_all(&calls).await?.into_iter().map(|answer| {
        let entry = answer?.object()?;
        children.iter().position(|child| *child == entry)
    });
    let found: Vec<_> = found.collect();
    let first = found[0].unwrap_or_default();
    let last = found[1].unwrap_or(first + MOST_CHILDREN).min(first + MOST_CHILDREN);
    Ok(children.into_iter().skip(first).take(last.saturating_sub(first) + 1).collect())
}

// --- what elements can do ---

/// Whether an app says that it did what it was asked.
async fn does(bus: &Bus, call: Call<'_>) -> Result<bool> {
    let answer = bus.ask_all(&[call]).await?.pop().flatten();
    Ok(answer.is_some_and(|mut answer| answer.is().unwrap_or(true)))
}

/// Does what a click on it would do.
pub async fn use_it(bus: &Bus, object: &Object) -> Result<bool> {
    does(bus, ask(object, ACTION, "DoAction", &[Value::Int(0)])).await
}

pub async fn take_focus(bus: &Bus, object: &Object) -> Result<bool> {
    does(bus, ask(object, COMPONENT, "GrabFocus", &[])).await
}

pub async fn show(bus: &Bus, object: &Object) -> Result<bool> {
    const ANYWHERE: u32 = 6;
    does(bus, ask(object, COMPONENT, "ScrollTo", &[Value::Count(ANYWHERE)])).await
}

pub async fn set_text(bus: &Bus, object: &Object, text: &str) -> Result<bool> {
    does(bus, ask(object, EDITABLE, "SetTextContents", &[Value::Text(text)])).await
}

pub async fn set_number(bus: &Bus, object: &Object, number: f64) -> Result<bool> {
    let values = [Value::Text(VALUE), Value::Text("CurrentValue"), Value::AnyNumber(number)];
    let answer = bus.ask_all(&[ask(object, "org.freedesktop.DBus.Properties", "Set", &values)]).await?;
    Ok(answer.into_iter().next().flatten().is_some())
}
