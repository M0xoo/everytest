//! A running app: what its windows show, and how they are used.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use everytest_app_sdk::{Area, Driver, Element, Finger, Point, Screen};
use everytest_plugin_sdk::{
    PluginError, Result,
    phases::{self, note},
};
use tokio::{
    task::spawn_blocking,
    time::{Instant, sleep, timeout},
};
use windows::Win32::UI::Accessibility::*;

use super::{
    hidden,
    keys::Key,
    picture,
    process::Process,
    uia::{Known, Node},
    window::{Window, is_disabled, position},
};
use crate::{
    film::Camera,
    seen::{Seen, meet},
    start::Start,
};

/// How long an app may take until it shows a window.
const STARTS_WITHIN: Duration = Duration::from_secs(30);
const ENDS_WITHIN: Duration = Duration::from_secs(2);
/// An app that shows a dialog may only answer once that is closed.
const ACTS_WITHIN: Duration = Duration::from_secs(2);
/// How long it gets for the rest once a window came or went.
const ENDS_ACTING_WITHIN: Duration = Duration::from_millis(50);
/// How long an app may take to open a menu.
const OPENS_WITHIN: Duration = Duration::from_secs(1);
/// An app that ends loses its windows first, and this much later at most its process.
const GONE_WITHIN: Duration = Duration::from_millis(500);
/// How long to wait before looking again.
const PAUSE: Duration = Duration::from_millis(15);
const SHORT_PAUSE: Duration = Duration::from_millis(1);
/// Deeper than any app goes that has no mistake in what it tells.
const DEEPEST: usize = 100;

pub struct App {
    process: Arc<Process>,
    log: PathBuf,
    /// Whether it had a window at the last look.
    had_window: AtomicBool,
    /// What was copied. That of the computer belongs to whoever sits there.
    pub clipboard: Mutex<String>,
    /// What the last look found, and what stands for each of its elements.
    seen: Mutex<Seen<Node>>,
    /// What was used last, if it is something that takes a value but never the focus.
    used: Mutex<Option<Node>>,
}

fn windows_of(process: &Process) -> Vec<Window> {
    Window::all(&process.ids())
}

/// The one that takes keys: the frontmost that no dialog keeps from it.
fn front_of(process: &Process) -> Result<Window> {
    let windows = windows_of(process);
    let front = windows.iter().find(|window| window.is_enabled()).or_else(|| windows.first());
    front.copied().ok_or_else(|| PluginError::invalid("the app has no window"))
}

/// What keys go to. An app in the background has it all the same, once a window of it believes to be in front.
fn listener_of(process: &Process) -> Result<Window> {
    let front = front_of(process)?;
    if front.focus().is_none() {
        front.activate();
    }
    Ok(front.focus().unwrap_or(front))
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    spawn_blocking(work).await.map_err(PluginError::internal)
}

impl App {
    pub async fn start(start: Start<'_>) -> Result<Self> {
        if !hidden::has_windows() {
            return Err(PluginError::invalid(
                "Windows shows no windows here; somebody has to be signed in, and tests have to run there and not in a service or \
                 over SSH",
            ));
        }
        let app = Self {
            process: Arc::new(Process::start(&start)?),
            log: start.log.to_owned(),
            had_window: AtomicBool::new(false),
            clipboard: Mutex::default(),
            seen: Mutex::default(),
            used: Mutex::default(),
        };
        let end = Instant::now() + STARTS_WITHIN;
        while app.windows().await?.is_empty() && Instant::now() < end {
            sleep(PAUSE).await;
        }
        let process = Arc::clone(&app.process);
        blocking(move || {
            if let Ok(front) = front_of(&process) {
                front.activate();
            }
        })
        .await?;
        Ok(app)
    }

    /// Asks it to close as a user would. One that asks back has nobody to answer.
    pub async fn stop(&self) {
        let windows = windows_of(&self.process);
        if windows.iter().all(|window| window.is_enabled()) {
            windows.iter().filter(|window| window.can_be_used()).for_each(|window| window.close());
            let gone = async {
                while self.process.ended().is_none() && windows_of(&self.process).iter().all(|window| window.is_enabled()) {
                    sleep(PAUSE).await;
                }
            };
            let _ = timeout(ENDS_WITHIN, gone).await;
        }
        self.process.kill();
    }

    /// Why the app is not there any more, if it is not.
    pub fn farewell(&self) -> Option<String> {
        // Windows and .NET mark their own codes with the highest bits.
        const FAILED: u32 = 0x8000_0000;
        let code = self.process.ended()?;
        Some(if code & FAILED == 0 {
            format!("The app ended with exit code {code}")
        } else {
            format!("The app crashed with exit code {code:#010X}")
        })
    }

    pub fn camera(&self) -> Camera {
        let process = Arc::clone(&self.process);
        Box::new(move || picture::take(front_of(&process)?))
    }

    pub fn logs(&self) -> String {
        std::fs::read(&self.log).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
    }

    async fn windows(&self) -> Result<Vec<Window>> {
        let mut end = None;
        loop {
            if let Some(farewell) = self.farewell() {
                return Err(PluginError::closed(farewell));
            }
            let windows = windows_of(&self.process);
            let is_there = !windows.is_empty();
            let had_window = self.had_window.swap(is_there, Ordering::Relaxed);
            if had_window && !is_there {
                end = Some(Instant::now() + GONE_WITHIN);
            }
            if is_there || end.is_none_or(|end| Instant::now() >= end) {
                return Ok(windows);
            }
            sleep(SHORT_PAUSE).await;
        }
    }

    fn last_seen(&self) -> Seen<Node> {
        self.seen.lock().unwrap().clone()
    }

    /// Has the app do something, without waiting for what it does then. One that opens a dialog is busy until that is closed.
    /// So one that is still busy with something else has to come to an end first.
    async fn act<T: Send + 'static>(&self, act: impl FnOnce() -> T + Send + 'static) -> Result<Option<T>> {
        let process = Arc::clone(&self.process);
        blocking(move || front_of(&process).map_or(Ok(()), Window::listen)).await??;
        let before = windows_of(&self.process);
        let began = Instant::now();
        let mut end = began + ACTS_WITHIN;
        let mut has_reacted = false;
        let mut acting = spawn_blocking(act);
        loop {
            tokio::select! {
                done = &mut acting => return done.map(Some).map_err(PluginError::internal),
                () = sleep(SHORT_PAUSE) => {}
            }
            if windows_of(&self.process) != before {
                has_reacted = true;
                end = end.min(Instant::now() + ENDS_ACTING_WITHIN);
            }
            if Instant::now() >= end {
                if !has_reacted {
                    note(phases::HANDLE, Some(phases::UNANSWERED.into()), began, began.elapsed());
                }
                return Ok(None);
            }
        }
    }

    /// Chooses something in the menu bar, once it is there and can be used.
    pub async fn choose(&self, path: Vec<String>, end: Instant) -> Result<()> {
        loop {
            match self.choose_now(path.clone()).await {
                Err(_) if Instant::now() < end && self.farewell().is_none() => sleep(PAUSE).await,
                done => return done,
            }
        }
    }

    async fn choose_now(&self, path: Vec<String>) -> Result<()> {
        // Menus of Windows itself take a message, and never have to open.
        if let Some(menu) = self.windows().await?.iter().filter(|window| window.is_enabled()).find_map(|window| window.menu()) {
            return menu.choose(&path);
        }
        let screen = self.look().await?;
        let Seen { nodes, .. } = self.last_seen();
        let bar =
            (0..nodes.len()).find(|element| screen.elements[*element].role == "menubar" && screen.elements[*element].window == 0);
        let bar = bar.map(|bar| nodes[bar].clone()).ok_or_else(|| PluginError::invalid("the app has no menu bar"))?;
        let process = Arc::clone(&self.process);
        let item = blocking(move || {
            let mut opened: Option<Node> = None;
            let found = find_in_menu(&process, &bar, &path, &mut opened);
            if found.is_err()
                && let Some(menu) = opened
            {
                menu.open(false);
            }
            found
        })
        .await??;
        let take = move || match item {
            (item, Some(window)) => window.click_inside(item.know().area.middle(), 1),
            (item, None) => item.invoke().then_some(()).ok_or_else(|| PluginError::internal("the app did not take it")),
        };
        self.act(take).await?.unwrap_or(Ok(()))
    }

    /// Opens the menu of an element of the last look.
    pub async fn open_menu(&self, element: usize) -> Result<()> {
        let seen = self.last_seen();
        let area = seen.screen.elements.get(element).map(|element| element.area).unwrap_or_default();
        let nodes = seen.at(area.middle(), Some(element));
        let open = move || match window_around(&nodes) {
            Some(window) => window.ask_for_menu(area.middle()),
            None if nodes.first().is_some_and(Node::show_menu) => Ok(()),
            None => Err(PluginError::invalid("nothing there has a menu")),
        };
        self.act(open).await?.unwrap_or(Ok(()))
    }

    async fn focused(&self) -> Result<Option<Node>> {
        // A look takes a while, and the last one still holds if the same control has the focus.
        let Seen { screen, nodes } = self.last_seen();
        let known = nodes.iter().zip(&screen.elements).find(|(_, element)| element.is_focused).map(|(node, _)| node);
        if let Some(node) = known
            && let window = node.know().window
            && window.exists()
            && front_of(&self.process)?.focus() == Some(window)
        {
            return Ok(Some(node.clone()));
        }
        let screen = self.look().await?;
        let focused = screen.elements.iter().position(|element| element.is_focused);
        Ok(focused.and_then(|element| self.last_seen().nodes.get(element).cloned()))
    }

    /// Copies, cuts and pastes text. Answers false where that is up to the app.
    async fn use_clipboard(&self, key: char) -> Result<bool> {
        let Some(focused) = self.focused().await? else { return Ok(false) };
        let copied = self.clipboard.lock().unwrap().clone();
        let process = Arc::clone(&self.process);
        let edit = move || {
            let known = focused.know();
            let of_field = || {
                let (from, to) = known.window.selection()?;
                let units: Vec<_> = focused.current_value()?.encode_utf16().collect();
                Some(String::from_utf16_lossy(units.get(from..to)?))
            };
            let Some(selected) = focused.selected_text().or_else(of_field) else { return Ok(None) };
            match key {
                'v' => listener_of(&process)?.write(&copied)?,
                'x' if !selected.is_empty() => listener_of(&process)?.press(&Key::parse("Delete")?)?,
                _ => {}
            }
            Ok(Some(if key == 'v' { copied } else { selected }))
        };
        let edited: Option<String> = blocking(edit).await??;
        let is_done = edited.is_some();
        // Nothing selected leaves what was copied before.
        if let Some(text) = edited.filter(|text| !text.is_empty()) {
            *self.clipboard.lock().unwrap() = text;
        }
        Ok(is_done)
    }

    async fn scroll(&self, from: Point, to: Point) -> Result<()> {
        let nodes = self.last_seen().at(from, None);
        let (across, down) = (from.x - to.x, from.y - to.y);
        let scroll = move || {
            if nodes.iter().any(|node| node.scroll(across, down)) {
                return Ok(());
            }
            let window = window_around(&nodes).ok_or_else(|| PluginError::invalid("nothing there can be scrolled"))?;
            window.wheel(from, across, down)
        };
        self.act(scroll).await?.unwrap_or(Ok(()))
    }
}

/// Opens what is on the way, and answers what is at the end of it, with its window if that has to be clicked.
fn find_in_menu(process: &Process, bar: &Node, path: &[String], opened: &mut Option<Node>) -> Result<(Node, Option<Window>)> {
    let items_in = |menu: &Node| -> Vec<Node> {
        let mut items = Vec::new();
        let mut inner = menu.children();
        // Between an entry and what is in it can be the menu itself.
        while let Some(node) = inner.pop() {
            match role(&node.know()) {
                "menuitem" => items.push(node),
                _ => inner.extend(node.children()),
            }
        }
        items.reverse();
        items
    };
    let before = windows_of(process);
    let mut items = items_in(bar);
    for (depth, name) in path.iter().enumerate() {
        let names: Vec<_> = items.iter().map(|item| item.know().name).collect();
        let item = items.swap_remove(position(&names, name)?);
        if !item.know().is_enabled {
            return Err(is_disabled());
        }
        if depth + 1 == path.len() {
            let middle = item.know().area.middle();
            let is_new = |window: &Window| !before.contains(window) && window.is_from_forms() && window.area().has(middle);
            return Ok((item, windows_of(process).into_iter().find(is_new)));
        }
        let before = windows_of(process);
        if !item.open(true) {
            return Err(PluginError::invalid(format!("{name:?} is not a menu")));
        }
        opened.get_or_insert_with(|| item.clone());
        let end = std::time::Instant::now() + OPENS_WITHIN;
        items = loop {
            let inside = item.again().map(|item| items_in(&item)).unwrap_or_default();
            if !inside.is_empty() {
                break inside;
            }
            // Some menus are windows of their own, and not in what opened them.
            let new = windows_of(process).into_iter().find(|window| !before.contains(window));
            let inside = new.and_then(|menu| Node::of(menu, false).ok()?).map(|menu| items_in(&menu)).unwrap_or_default();
            if !inside.is_empty() || std::time::Instant::now() >= end {
                break inside;
            }
            std::thread::sleep(SHORT_PAUSE);
        };
    }
    Err(PluginError::invalid("menu() needs the names on the way"))
}

/// By the names of ARIA; empty for what only holds others.
#[expect(non_upper_case_globals, reason = "this is how Windows writes them")]
fn role(known: &Known) -> &'static str {
    /// What pages can say that is not among the kinds of Windows.
    const OF_PAGES: &[&str] = &["alert", "dialog", "heading", "listitem", "searchbox", "switch", "list", "listbox", "option"];
    // Pages say this also of what a list that opens has to choose from.
    if known.aria == "listitem" && known.is_selectable {
        return "option";
    }
    if let Some(role) = OF_PAGES.iter().find(|role| **role == known.aria) {
        return role;
    }
    match UIA_CONTROLTYPE_ID(known.kind) {
        UIA_ButtonControlTypeId | UIA_SplitButtonControlTypeId => "button",
        UIA_CheckBoxControlTypeId => "checkbox",
        UIA_ComboBoxControlTypeId => "combobox",
        UIA_EditControlTypeId => "textbox",
        UIA_DocumentControlTypeId if is_field(known) => "textbox",
        UIA_DocumentControlTypeId => "document",
        UIA_HyperlinkControlTypeId => "link",
        UIA_ImageControlTypeId => "img",
        UIA_ListControlTypeId => "listbox",
        UIA_ListItemControlTypeId => "option",
        UIA_MenuControlTypeId => "menu",
        UIA_MenuBarControlTypeId => "menubar",
        UIA_MenuItemControlTypeId => "menuitem",
        UIA_ProgressBarControlTypeId => "progressbar",
        UIA_RadioButtonControlTypeId => "radio",
        UIA_SliderControlTypeId => "slider",
        UIA_SpinnerControlTypeId => "spinbutton",
        UIA_StatusBarControlTypeId => "status",
        UIA_TabControlTypeId => "tablist",
        UIA_TabItemControlTypeId => "tab",
        UIA_TextControlTypeId => "text",
        UIA_ToolBarControlTypeId => "toolbar",
        UIA_ToolTipControlTypeId => "tooltip",
        UIA_TreeControlTypeId => "tree",
        UIA_TreeItemControlTypeId => "treeitem",
        UIA_DataGridControlTypeId | UIA_TableControlTypeId => "table",
        UIA_DataItemControlTypeId => "row",
        UIA_HeaderItemControlTypeId => "columnheader",
        UIA_GroupControlTypeId => "group",
        UIA_WindowControlTypeId if known.is_modal || known.class == "#32770" => "dialog",
        UIA_WindowControlTypeId => "window",
        _ => "",
    }
}

/// Long texts are documents, whether they are to read or to write.
fn is_field(known: &Known) -> bool {
    known.aria.is_empty() && !known.is_read_only && (known.has_value || known.class.to_lowercase().contains("edit"))
}

const CALLED_BY_CONTENT: &[&str] =
    &["button", "cell", "checkbox", "columnheader", "link", "menuitem", "option", "radio", "row", "tab", "treeitem"];

#[derive(Default)]
struct Look {
    before: bool,
    asked: std::cell::Cell<u32>,
    screen: Screen,
    seen: Vec<Node>,
    used: Option<Node>,
    /// Those that are windows on their own; some are also in the window they belong to.
    windows: Vec<Window>,
    /// The window that is each element, and whether it says that it has the focus.
    about: Vec<(Window, bool)>,
    /// Whether some did not say who has the focus: to ask that of each row takes lists long.
    lacks_focus: bool,
}

impl Look {
    /// `clip` is what can be seen of whatever is around it.
    fn take_in(&mut self, node: Node, parent: Option<usize>, clip: Option<Area>, depth: usize) {
        let known = if self.before { node.know_before() } else { node.know() };
        let is_window = known.window.exists() && self.windows.contains(&known.window);
        if UIA_CONTROLTYPE_ID(known.kind) == UIA_ScrollBarControlTypeId || (depth > 0 && is_window) {
            return;
        }
        let around = parent.map(|parent| &*self.screen.elements[parent].role).unwrap_or_default();
        let is_said = parent.is_some_and(|parent| self.screen.elements[parent].label == known.name);
        // What is written on something is also what it is called, and would be found twice.
        if is_said && role(&known) == "text" && CALLED_BY_CONTENT.contains(&around) {
            return;
        }
        let role = match role(&known) {
            // The parts of a row say the same of themselves as the row.
            "row" if around == "row" => "cell",
            // The menu in the corner of a window is not that of the app.
            "menubar" if known.name == "System" || known.id == "SystemMenuBar" => "",
            role => role,
        };
        let is_list = matches!(role, "listbox" | "tree" | "table");
        // Menus go beyond the window they belong to, and so do the lists that open.
        let is_apart = role == "menu" || (is_list && around == "combobox");
        let clip = clip.filter(|_| !is_apart).unwrap_or(known.area);
        let area = meet(&known.area, &clip);
        let is_editable = matches!(role, "textbox" | "searchbox") && !known.is_read_only;
        let holds_value = matches!(role, "textbox" | "searchbox" | "combobox" | "spinbutton" | "slider" | "progressbar" | "cell");
        let text = match known.number.filter(|_| holds_value) {
            Some(number) if known.value.is_empty() => number.to_string(),
            _ if role == "text" => known.name.clone(),
            _ if known.is_password || !holds_value => String::new(),
            _ if known.has_value => known.value,
            _ if role == "textbox" && known.has_text => node.text().unwrap_or_default(),
            _ => String::new(),
        };
        let is_checkable = matches!(role, "checkbox" | "radio" | "switch" | "menuitem" | "button" | "option" | "treeitem");
        let is_radio = role == "radio" && known.is_on.is_none();
        let index = self.screen.elements.len();
        self.screen.elements.push(Element {
            parent,
            window: 0,
            role: role.into(),
            text,
            label: if role == "text" { String::new() } else { known.name },
            placeholder: if is_editable { known.hint } else { String::new() },
            id: known.id,
            area,
            is_visible: !area.is_empty() && !(known.is_offscreen && is_on_screen(&known.area)),
            is_enabled: known.is_enabled,
            is_checked: known.is_on.filter(|_| is_checkable).or_else(|| is_radio.then_some(known.is_selected)),
            is_selected: known.is_selected && !is_radio,
            is_focused: self.used.as_ref().is_some_and(|used| used.is(&node)),
            is_editable,
            is_secret: known.is_password,
            is_scrollable: known.is_scrollable || (known.window.exists() && known.window.has_scroll_bars()),
            ..Element::default()
        });
        self.about.push((known.window, known.is_focused));
        let narrows = is_list || matches!(role, "window" | "dialog" | "menu") || self.screen.elements[index].is_scrollable;
        let clip = if narrows { area } else { clip };
        let children = if depth < DEEPEST { node.children() } else { Vec::new() };
        self.seen.push(node);
        children.into_iter().for_each(|child| self.take_in(child, Some(index), Some(clip), depth + 1));
    }

    /// A list that opened can be a window of its own, and in what opened it as well. Only there it says what it belongs to.
    fn drop_twins(&mut self) {
        let roots = |look: &Self| -> Vec<usize> {
            (0..look.seen.len()).filter(|element| look.screen.elements[*element].parent.is_none()).collect()
        };
        for start in roots(self).into_iter().rev() {
            let end = roots(self).into_iter().find(|root| *root > start).unwrap_or(self.seen.len());
            let elements = &self.screen.elements;
            let inner = (start..end).find(|element| elements[*element].role == "option");
            let Some(inner) = inner.filter(|_| elements[start].label.is_empty()) else { continue };
            let about = |element: usize| (&elements[element].role, &elements[element].label, elements[element].area);
            let is_twin = |other: usize| !(start..end).contains(&other) && about(other) == about(inner);
            if !(0..elements.len()).any(is_twin) {
                continue;
            }
            self.screen.elements.drain(start..end);
            self.seen.drain(start..end);
            self.about.drain(start..end);
            for element in &mut self.screen.elements[start..] {
                element.parent = element.parent.map(|parent| parent - (end - start));
            }
        }
    }

    /// Whoever uses the app cannot get at a window that waits for a dialog, and neither can tests.
    fn cover(&mut self) {
        const EVERYWHERE: Area = Area { left: f64::MIN, top: f64::MIN, right: f64::MAX, bottom: f64::MAX };
        let waits = |window: &Window| !window.is_enabled();
        if !self.windows.iter().any(waits) || self.windows.iter().all(waits) {
            return;
        }
        let elements = &self.screen.elements;
        let root = |element: usize| self.screen.around(element).last().unwrap_or(element);
        let covered: Vec<_> = (0..elements.len()).filter(|element| waits(&self.about[root(*element)].0)).collect();
        self.screen.windows.push(EVERYWHERE);
        for element in covered {
            self.screen.elements[element].window = 1;
            // It is only the dialog that keeps the window from being used.
            self.screen.elements[element].is_enabled |= self.screen.elements[element].parent.is_none();
        }
    }

    /// Windows knows which window of the app has the focus, and that may say what in it has.
    fn find_focus(&mut self, focus: Option<Window>) {
        if self.used.is_some() {
            return;
        }
        let holder = focus.and_then(|focus| self.about.iter().position(|(window, _)| *window == focus));
        let says_so = |element: &usize| self.about[*element].1;
        let is_in = |element: &usize| holder.is_none_or(|holder| self.screen.around(*element).any(|outer| outer == holder));
        let inner = (0..self.about.len()).filter(says_so).rfind(is_in);
        let asked = || if !self.before && self.lacks_focus && focus.is_some() { self.ask_for_focus(holder) } else { None };
        if let Some(focused) = inner.or_else(asked).or(holder) {
            self.screen.elements[focused].is_focused = true;
        }
    }

    /// Asks for what has the focus in the window that holds it. Windows inside that one do not have it.
    fn ask_for_focus(&self, holder: Option<usize>) -> Option<usize> {
        self.asked.set(1);
        let elements = &self.screen.elements;
        let has_focus = |element: &usize| self.seen[*element].has_focus();
        let Some(holder) = holder else { return (0..elements.len()).rfind(has_focus) };
        let is_within =
            |element: usize, outer: usize| element == outer || self.screen.around(element).any(|around| around == outer);
        let mut rows = (holder..elements.len())
            .filter(|row| elements[*row].parent == Some(holder) && matches!(&*elements[*row].role, "row" | "option"));
        if let Some(row) = self.about[holder].0.focused_row() {
            // Without such a row it is the list itself.
            let row = rows.nth(row)?;
            return (row..elements.len()).filter(|element| is_within(*element, row)).rfind(has_focus);
        }
        let window_of = |element: usize| {
            std::iter::once(element).chain(self.screen.around(element)).find(|around| self.about[*around].0.exists())
        };
        (holder + 1..elements.len()).filter(|element| window_of(*element) == Some(holder)).rfind(has_focus)
    }
}

/// Whether any of it is where screens are. What is not there says so, but tests need no screen.
fn is_on_screen(area: &Area) -> bool {
    !meet(area, &Window::screens()).is_empty()
}

/// The window that something is, or is drawn in.
fn window_around(nodes: &[Node]) -> Option<Window> {
    nodes.iter().map(|node| node.know().window).find(|window| window.exists())
}

/// What to do about a click, from the inside out. Answers what takes a value but not the focus. `openers` have lists that open.
fn click(nodes: &[Node], openers: &[Node], point: Point, focus: &impl Fn(&Node) -> bool) -> Option<Option<Node>> {
    for (at, node) in nodes.iter().enumerate() {
        let known = node.know();
        let window = window_around(&nodes[at..]).unwrap_or_default();
        let is_window = window.exists() && window == known.window;
        // Controls that WPF draws get the focus with the mouse, and keys then go to them.
        let takes_focus =
            matches!(role(&known), "option" | "row" | "treeitem" | "tab" | "radio" | "checkbox" | "switch" | "button");
        if takes_focus && window.is_from_wpf() && node.can_take_focus() {
            focus(node);
        }
        let is_done = match role(&known) {
            "button" | "checkbox" | "radio" if is_window && (window.is_kind("BUTTON") || window.is_from_forms()) => {
                window.press_button().is_ok()
            }
            // These would change what is chosen, but not tell the app.
            "option" if window.is_kind("LISTBOX") => window.click_inside(point, 1).is_ok(),
            // Chosen in another way, keys go on from the row that had them before.
            "option" if window.is_kind("SYSLISTVIEW32") => {
                let is_clicked = window.click_inside(point, 1).is_ok();
                // Some lists only take a click on the name.
                if is_clicked && !node.is_selected() && !node.select_with_focus() {
                    node.select();
                }
                is_clicked
            }
            "tab" if window.is_kind("TABCONTROL") => window.click_inside(point, 1).is_ok(),
            "columnheader" if window.is_kind("SYSHEADER") => window.click_inside(point, 1).is_ok(),
            "button" | "menuitem" if !is_window && window.is_from_forms() && window.is_inside(point) => {
                window.click_inside(point, 1).is_ok()
            }
            // A name that can be changed, not yet a field: the click is for its row.
            "textbox" if window.is_kind("SYSLISTVIEW32") => false,
            // That of a page may do something when it is clicked, such as open a calendar.
            "textbox" | "searchbox" if !known.aria.is_empty() && window.click(point, 1).is_ok() => {
                return Some((!node.gets_focus()).then(|| node.clone()));
            }
            "textbox" | "searchbox" | "spinbutton" | "slider" => return Some((!focus(node)).then(|| node.clone())),
            "combobox" => node.open(!node.is_open()),
            "option" | "row" | "treeitem" | "tab" | "radio" => {
                // As with a mouse, keys then go to the list.
                if role(&known) != "radio" && window.focus() != Some(window) {
                    window.take_focus();
                }
                let is_done = node.select();
                // Choosing from a list that opened closes it. A list that is a window of its own may not say what opened it.
                if is_done {
                    let around = nodes[at..].iter().find(|node| role(&node.know()) == "combobox");
                    if let Some(opener) = around.or_else(|| openers.iter().find(|opener| opener.is_open())) {
                        opener.open(false);
                    }
                }
                is_done || node.invoke()
            }
            "menuitem" => node.open(true) || node.invoke() || node.toggle(),
            "checkbox" | "switch" => node.toggle() || node.invoke(),
            "button" | "link" | "columnheader" | "cell" => node.invoke() || node.toggle() || node.select() || node.open(true),
            // A page hears of clicks anywhere in it.
            "document" if known.aria.is_empty() => focus(node),
            _ => false,
        };
        if is_done {
            return Some(None);
        }
    }
    None
}

impl Driver for App {
    const TOUCHES_PLACES: bool = false;

    async fn look(&self) -> Result<Screen> {
        let used = self.used.lock().unwrap().clone();
        let once = |windows: Vec<Window>, used: Option<Node>, before: bool| -> Result<Option<Look>> {
            let mut look = Look { used, windows, before, ..Look::default() };
            for window in look.windows.clone() {
                let has_list = window.has_list();
                look.lacks_focus |= has_list;
                match if before { Node::of_before(window)? } else { Node::of(window, !has_list)? } {
                    Some(node) => look.take_in(node, None, None, 0),
                    None => return Ok(None),
                }
                // Of an app that is busy or about to end, only the frames of its windows can be seen.
                if !window.answers() {
                    return Ok(None);
                }
            }
            look.drop_twins();
            look.cover();
            let front = look.windows.iter().find(|window| window.is_enabled());
            look.find_focus(front.and_then(|front| front.focus()));
            Ok(Some(look))
        };
        static ROUND: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let look = move |windows: Vec<Window>, used: Option<Node>| -> Result<Option<Look>> {
            use std::io::Write;
            let round = ROUND.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let timed = |before: bool| -> Result<Option<(Look, f64)>> {
                let began = Instant::now();
                Ok(once(windows.clone(), used.clone(), before)?.map(|look| (look, began.elapsed().as_secs_f64() * 1e3)))
            };
            // Before and after in turns; the third tells whether the app itself changed meanwhile.
            let first = round % 2 == 0;
            let (Some(a), Some(b), Some(c)) = (timed(first)?, timed(!first)?, timed(first)?) else { return Ok(None) };
            let told = |look: &Look| format!("{:?} {:?}", look.screen.elements, look.screen.windows);
            let verdict = match (told(&a.0) == told(&c.0), told(&a.0) == told(&b.0)) { (_, true) => "same", (true, false) => "DIFFERENT", _ => "moving" };
            let (before, after) = if first { (&a, &b) } else { (&b, &a) };
            let focus = |look: &Look| look.screen.elements.iter().position(|element| element.is_focused);
            let role = focus(&after.0).map(|at| after.0.screen.elements[at].role.to_string()).unwrap_or_default();
            let class = after.0.windows[0].class();
            let mut line = format!("LOOK {} nodes={} before={:.1} after={:.1} asked={} focus={role}({:?}/{:?}) {verdict}", &class[..class.len().min(14)], after.0.seen.len(), before.1, after.1, after.0.asked.get(), focus(&before.0), focus(&after.0));
            if verdict == "DIFFERENT" {
                for (x, y) in before.0.screen.elements.iter().zip(&after.0.screen.elements).filter(|(x, y)| x != y).take(3) { line += &format!("\n  BEFORE {x:?}\n  AFTER  {y:?}") }
            }
            let file = std::fs::File::options().create(true).append(true).open(std::env::temp_dir().join("looks.txt"));
            let _ = writeln!(file.unwrap(), "{line}");
            Ok(Some(if first { b.0 } else { a.0 }))
        };
        let Look { mut screen, seen, .. } = loop {
            let (windows, used) = (self.windows().await?, used.clone());
            let seen: Result<Option<Look>> = blocking(move || look(windows, used)).await?;
            if let Some(look) = seen? {
                break look;
            }
            sleep(SHORT_PAUSE).await;
        };
        screen.title = screen.elements.first().map(|window| window.label.clone()).unwrap_or_default();
        *self.seen.lock().unwrap() = Seen { screen: Arc::new(screen.clone()), nodes: Arc::new(seen) };
        Ok(screen)
    }

    async fn wait(&self, _: u64, limit: Duration) -> Result<()> {
        sleep(PAUSE.min(limit)).await;
        Ok(())
    }

    async fn show(&self, element: usize) -> Result<bool> {
        let Seen { screen, nodes } = self.last_seen();
        let show = move || {
            let around = || std::iter::once(element).chain(screen.around(element));
            if around().filter_map(|element| nodes.get(element)).any(Node::show) {
                return true;
            }
            let wanted = screen.elements[element].area.middle();
            around().skip(1).filter(|outer| screen.elements[*outer].is_scrollable).any(|outer| {
                let from = screen.elements[outer].area.middle();
                nodes[outer].scroll(wanted.x - from.x, wanted.y - from.y)
            })
        };
        Ok(self.act(show).await?.unwrap_or(true))
    }

    async fn touch(&self, finger: &Finger) -> Result<bool> {
        let [(from, _), rest @ ..] = &*finger.path else { return Ok(true) };
        if let Some((to, _)) = rest.last() {
            return self.scroll(*from, *to).await.map(|()| true);
        }
        if !finger.held.is_zero() {
            return Err(PluginError::invalid("a mouse does not press long; openMenu() opens the menu of something"));
        }
        if finger.on.is_none() {
            self.look().await?;
        }
        let seen = self.last_seen();
        // A slider has parts to click that move it.
        let whole = finger.on.filter(|on| matches!(&*seen.screen.elements[*on].role, "slider" | "spinbutton"));
        let nodes = match whole {
            Some(on) => std::iter::once(on).chain(seen.screen.around(on)).map(|element| seen.nodes[element].clone()).collect(),
            None => seen.at(*from, finger.on),
        };
        let of_openers = seen.nodes.iter().zip(&seen.screen.elements).filter(|(_, element)| element.role == "combobox");
        let openers: Vec<_> = of_openers.map(|(node, _)| node.clone()).collect();
        let (point, process) = (*from, Arc::clone(&self.process));
        let touch = move || {
            let focus = |node: &Node| {
                let window = node.know().window;
                if window.exists() {
                    window.take_focus();
                    // One that waits for its app in front would not say that it has it.
                    return front_of(&process).is_ok_and(|front| front.focus() == Some(window)) || node.has_focus();
                }
                if let Ok(front) = front_of(&process)
                    && front.focus().is_none()
                {
                    front.activate();
                }
                node.take_focus()
            };
            if let Some(used) = click(&nodes, &openers, point, &focus) {
                return Ok(used);
            }
            let window = window_around(&nodes).ok_or_else(|| PluginError::invalid("nothing there can be clicked"))?;
            window.click(point, 1)?;
            Ok(None)
        };
        *self.used.lock().unwrap() = None;
        if let Some(used) = self.act(touch).await? {
            *self.used.lock().unwrap() = used?;
        }
        Ok(true)
    }

    async fn double_touch(&self, finger: &Finger) -> Result<bool> {
        let [(point, _), ..] = &*finger.path else { return Ok(true) };
        let nodes = self.last_seen().at(*point, finger.on);
        let point = *point;
        let window = window_around(&nodes).ok_or_else(|| PluginError::invalid("nothing there can be clicked"))?;
        self.act(move || window.click(point, 2)).await?.unwrap_or(Ok(())).map(|()| true)
    }

    async fn drag(&self, finger: &Finger) -> Result<bool> {
        let [(from, _), ..] = &*finger.path else { return Ok(true) };
        self.look().await?;
        let nodes = self.last_seen().at(*from, finger.on);
        let window = window_around(&nodes).ok_or_else(|| PluginError::invalid("nothing there can be dragged"))?;
        let path = finger.path.clone();
        blocking(move || window.drag(&path)).await??.then_some(true).ok_or_else(|| {
            PluginError::invalid("the app began to drag something that other apps can take, which only the real pointer can drop")
        })
    }

    async fn type_text(&self, text: &str) -> Result<()> {
        let (process, text) = (Arc::clone(&self.process), text.to_owned());
        blocking(move || listener_of(&process)?.write(&text)).await?
    }

    async fn set_text(&self, text: &str) -> Result<()> {
        let node = self.focused().await?.ok_or_else(|| PluginError::invalid("nothing has the focus"))?;
        let (typed, text) = (text, text.to_owned());
        let set = move || {
            let known = node.know();
            if known.window.is_kind("TRACKBAR") {
                return Some(text.parse().is_ok_and(|number| known.window.slide(number)));
            }
            if known.number.is_some() && (role(&known) == "slider" || !known.has_value) {
                return Some(text.parse().is_ok_and(|number| node.set_number(number)));
            }
            if known.is_read_only || !known.is_enabled {
                return Some(false);
            }
            if known.window.set_text(&text) || node.set_text(&text) {
                return Some(true);
            }
            // Those that take no text as a whole take it as a keyboard gives it.
            (!(node.select_all() || known.window.select_all())).then_some(false)
        };
        match self.act(set).await?.unwrap_or(Some(true)) {
            Some(true) => Ok(()),
            Some(false) => Err(PluginError::invalid("this does not take a text")),
            None if typed.is_empty() => self.press("Delete").await,
            None => self.type_text(typed).await,
        }
    }

    async fn hide_keyboard(&self) -> Result<bool> {
        Ok(true)
    }

    async fn press(&self, key: &str) -> Result<()> {
        if let Some(key @ ("a" | "c" | "x" | "v")) = key.strip_prefix("Control+").or_else(|| key.strip_prefix("ControlOrMeta+")) {
            // Not all fields know this one.
            let is_done = match key {
                "a" => match self.focused().await? {
                    Some(node) => blocking(move || node.select_all() || node.know().window.select_all()).await?,
                    None => false,
                },
                _ => self.use_clipboard(key.chars().next().unwrap_or_default()).await?,
            };
            if is_done {
                return Ok(());
            }
        }
        let (process, key) = (Arc::clone(&self.process), Key::parse(key)?);
        blocking(move || listener_of(&process)?.press(&key)).await?
    }

    async fn picture(&self) -> Result<Vec<u8>> {
        let process = Arc::clone(&self.process);
        blocking(move || picture::encode(picture::take(front_of(&process)?)?)).await?
    }
}
