//! A running app: what its windows show, and how they are used.

use std::{
    collections::HashMap,
    os::unix::process::ExitStatusExt,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use everytest_app_sdk::{Area, Driver, Element, Finger, Point, Screen};
use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    process::Command,
    task::spawn_blocking,
    time::{Instant, sleep, timeout},
};

use crate::{
    ax::{self, Known, Mouse, Node},
    behind::{Before, Keeper},
    crash,
    film::Camera,
    keys::Key,
    picture,
    process::Process,
    seen::{Seen, meet},
    start::Start,
};

/// How long an app may take until it shows a window.
const STARTS_WITHIN: Duration = Duration::from_secs(30);
const ENDS_WITHIN: Duration = Duration::from_secs(2);
/// An app that shows a dialog only answers once that is closed.
const ACTS_WITHIN: Duration = Duration::from_millis(200);
/// How long to wait before looking again.
const PAUSE: Duration = Duration::from_millis(15);
/// How long an app may take to say which window is in front, for a picture and for one of many.
const ANSWERS_WITHIN: Duration = Duration::from_secs(2);
const GLANCES_WITHIN: Duration = Duration::from_millis(100);
/// Deeper than any app goes that has no mistake in what it tells.
const DEEPEST: usize = 100;

pub struct App {
    pid: i32,
    root: Node,
    log: PathBuf,
    process: Process,
    keeper: Keeper,
    is_shown: bool,
    /// What was copied. That of the computer belongs to whoever sits there.
    pub clipboard: Mutex<String>,
    /// What the last look found, and what stands for each of its elements.
    seen: Mutex<Seen<Node>>,
    /// What was used last, if it is something that takes a value but never the focus.
    used: Mutex<Option<Node>>,
}

/// Has an app do something, without waiting for what it does then.
async fn act<T: Send + 'static>(act: impl FnOnce() -> T + Send + 'static) -> Result<Option<T>> {
    match timeout(ACTS_WITHIN, spawn_blocking(act)).await {
        Ok(done) => done.map(Some).map_err(PluginError::internal),
        Err(_) => Ok(None),
    }
}

fn name_of(signal: i32) -> &'static str {
    match signal {
        libc::SIGILL => " (SIGILL)",
        libc::SIGTRAP => " (SIGTRAP)",
        libc::SIGABRT => " (SIGABRT)",
        libc::SIGFPE => " (SIGFPE)",
        libc::SIGBUS => " (SIGBUS)",
        libc::SIGSEGV => " (SIGSEGV)",
        _ => "",
    }
}

impl App {
    pub async fn start(start: Start<'_>) -> Result<Self> {
        let is_shown = start.shown || !start.app.is_dir();
        let before = Before::now();
        let process = Process::start(&start).await?;
        let pid = process.pid;
        let keeper = before.stays_in_front_of(pid, !is_shown);
        let app = Self {
            pid,
            root: Node::app(pid),
            log: start.log.to_owned(),
            process,
            is_shown,
            keeper,
            clipboard: Mutex::default(),
            seen: Mutex::default(),
            used: Mutex::default(),
        };
        let end = Instant::now() + STARTS_WITHIN;
        while app.windows().await?.is_empty() && Instant::now() < end {
            sleep(PAUSE).await;
        }
        app.keeper.has_a_window();
        // Apps that draw with Chromium only describe their pages to those who ask.
        app.root.turn_on("AXManualAccessibility");
        Ok(app)
    }

    pub async fn stop(&self) {
        self.process.signal(libc::SIGTERM);
        let gone = async {
            while self.process.ended().is_none() {
                sleep(PAUSE).await;
            }
        };
        if timeout(ENDS_WITHIN, gone).await.is_err() {
            self.process.signal(libc::SIGKILL);
        }
    }

    /// Why the app is not there any more, if it is not.
    pub fn farewell(&self) -> Option<String> {
        let status = self.process.ended()?;
        Some(match status.signal() {
            Some(signal) => format!("The app crashed with signal {signal}{}", name_of(signal)),
            None => format!("The app ended with exit code {}", status.code().unwrap_or_default()),
        })
    }

    /// What it was doing when it crashed.
    pub async fn last_calls(&self) -> Vec<String> {
        crash::told_of(self.pid).await
    }

    pub fn camera(&self) -> Camera {
        let pid = self.pid;
        let mut last = None;
        Box::new(move || {
            // While the app is busy, it is still the same window.
            last = ax::front(pid, GLANCES_WITHIN).or(last.take());
            picture::take(last.clone().or_else(|| ax::some_front(pid)))
        })
    }

    pub fn logs(&self) -> String {
        std::fs::read(&self.log).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
    }

    async fn windows(&self) -> Result<Vec<Node>> {
        if let Some(farewell) = self.farewell() {
            return Err(PluginError::closed(farewell));
        }
        let root = self.root.clone();
        spawn_blocking(move || root.windows().unwrap_or_default()).await.map_err(PluginError::internal)
    }

    /// Chooses something in the menu bar.
    pub async fn choose(&self, path: Vec<String>, end: Instant) -> Result<()> {
        // An app that is still starting has only the menu of the system.
        while !self.has_menus().await? && Instant::now() < end && self.farewell().is_none() {
            sleep(PAUSE).await;
        }
        let item = self.menu_item(path).await?;
        let is_taken = act(move || item.perform("AXPress")).await?.unwrap_or(true);
        is_taken.then_some(()).ok_or_else(|| PluginError::internal("the app did not take it"))
    }

    async fn has_menus(&self) -> Result<bool> {
        let root = self.root.clone();
        let count = move || root.child("AXMenuBar").and_then(|bar| bar.know()).map_or(0, |bar| bar.children.len());
        Ok(spawn_blocking(count).await.map_err(PluginError::internal)? > 1)
    }

    async fn menu_item(&self, path: Vec<String>) -> Result<Node> {
        let root = self.root.clone();
        let find = move || {
            let mut at = root.child("AXMenuBar").ok_or_else(|| PluginError::invalid("the app has no menu bar"))?;
            for name in path {
                let mut children = at.know().map(|known| known.children).unwrap_or_default();
                // Between an entry and what is in it is the menu itself.
                if let [menu] = &*children
                    && let Some(menu) = menu.know().filter(|menu| menu.role == "AXMenu")
                {
                    children = menu.children;
                }
                let titles: Vec<_> =
                    children.iter().map(|child| child.know().map(|known| known.title).unwrap_or_default()).collect();
                let found = titles.iter().position(|title| *title == name).ok_or_else(|| {
                    let there: Vec<_> =
                        titles.iter().filter(|title| !title.is_empty()).map(|title| format!("{title:?}")).collect();
                    PluginError::invalid(format!("the menu has no {name:?}; it has {}", there.join(", ")))
                })?;
                at = children.swap_remove(found);
            }
            if at.know().is_some_and(|known| known.is_enabled == Some(false)) {
                return Err(PluginError::invalid("this menu item is disabled"));
            }
            Ok(at)
        };
        spawn_blocking(find).await.map_err(PluginError::internal)?
    }

    fn last_seen(&self) -> Seen<Node> {
        self.seen.lock().unwrap().clone()
    }

    pub async fn open_menu(&self, element: usize) -> Result<()> {
        let seen = self.last_seen();
        let area = seen.screen.elements.get(element).map(|element| element.area).unwrap_or_default();
        let nodes = seen.at(area.middle(), Some(element));
        let mouse = self.mouse(&nodes)?;
        // With AXShowMenu the app would not hear what the menu is for.
        let open = move || {
            let has_menu = nodes.iter().any(|node| node.can("AXShowMenu"));
            if has_menu {
                mouse.right_click(area.middle());
            }
            has_menu
        };
        act(open).await?.unwrap_or(true).then_some(()).ok_or_else(|| PluginError::invalid("nothing there has a menu"))
    }

    /// Waits until a menu is closed, as an app only does then what was chosen in it.
    async fn closes(&self, menu: Node, owner: Node) -> Result<()> {
        let root = self.root.clone();
        let end = Instant::now() + ANSWERS_WITHIN;
        let closes = move || {
            while owner.know().is_some_and(|known| known.children.contains(&menu)) {
                if Instant::now() > end {
                    return false;
                }
                thread::sleep(Duration::from_millis(5));
            }
            // It has done that before the first answer by the time of the second.
            let _ = root.windows().is_some() && root.windows().is_some();
            true
        };
        // An app that answers nothing is at it.
        let is_closed = timeout(ANSWERS_WITHIN * 2, spawn_blocking(closes)).await.unwrap_or(Ok(true));
        is_closed
            .map_err(PluginError::internal)?
            .then_some(())
            .ok_or_else(|| PluginError::invalid("the menu stays open, so it is not known whether the app does what was chosen"))
    }

    async fn focused(&self) -> Result<Option<Node>> {
        let screen = self.look().await?;
        let focused = screen.elements.iter().position(|element| element.is_focused);
        Ok(focused.and_then(|element| self.last_seen().nodes.get(element).cloned()))
    }

    /// The mouse for what is at a point.
    fn mouse(&self, nodes: &[Node]) -> Result<Mouse> {
        if !self.is_shown {
            return Err(PluginError::invalid(
                "this takes a mouse, and a hidden app has none; desktopOptions: { shown: true } puts it on the screen",
            ));
        }
        let window = nodes.iter().find_map(Node::window_number).unwrap_or_default();
        let corner = nodes.last().and_then(Node::know).map(|window| Point { x: window.area.left, y: window.area.top });
        Ok(Mouse { pid: self.pid, window, corner: corner.unwrap_or_default() })
    }

    /// Copies, cuts and pastes text. Answers false where that is up to the app.
    async fn use_clipboard(&self, key: &str) -> Result<bool> {
        let Some(focused) = self.focused().await? else { return Ok(false) };
        let copied = self.clipboard.lock().unwrap().clone();
        let key = key.to_owned();
        let edit = move || {
            let selected = focused.selected_text()?;
            let is_done = match &*key {
                "c" => true,
                "x" => focused.replace_selected(""),
                _ => focused.replace_selected(&copied),
            };
            is_done.then_some(if key == "v" { copied } else { selected })
        };
        let edited = spawn_blocking(edit).await.map_err(PluginError::internal)?;
        let is_done = edited.is_some();
        // Nothing selected leaves what was copied before.
        if let Some(text) = edited.filter(|text| !text.is_empty()) {
            *self.clipboard.lock().unwrap() = text;
        }
        Ok(is_done)
    }

    /// The process that keys are for: that of a file panel is not that of the app.
    async fn listener(&self) -> Result<i32> {
        self.look().await?;
        let Seen { screen, nodes } = self.last_seen();
        let is_in_dialog = |element: &usize| screen.around(*element).any(|outer| screen.elements[outer].role == "dialog");
        let focused = screen.elements.iter().position(|element| element.is_focused);
        let front = || (0..nodes.len()).find(|element| is_in_dialog(element) && nodes[*element].pid() != Some(self.pid));
        let element = focused.filter(|element| nodes[*element].pid() != Some(self.pid)).or_else(front);
        Ok(element.and_then(|element| nodes[element].pid()).unwrap_or(self.pid))
    }

    async fn scroll(&self, from: Point, to: Point) -> Result<()> {
        self.look().await?;
        let nodes = self.last_seen().at(from, None);
        let (across, down) = (from.x - to.x, from.y - to.y);
        let scroll = move || {
            nodes.iter().any(|area| {
                let known = area.know().filter(|known| known.role == "AXScrollArea");
                known.is_some_and(|known| {
                    let is_across = across.abs() > down.abs();
                    let moves = if is_across { scroll_by(area, &known, across, 0.0) } else { scroll_by(area, &known, 0.0, down) };
                    moves
                        || area.perform(match (is_across, across > 0.0, down > 0.0) {
                            (true, true, _) => "AXScrollRightByPage",
                            (true, false, _) => "AXScrollLeftByPage",
                            (false, _, true) => "AXScrollDownByPage",
                            (false, _, false) => "AXScrollUpByPage",
                        })
                })
            })
        };
        let scrolled = spawn_blocking(scroll).await.map_err(PluginError::internal)?;
        scrolled.then_some(()).ok_or_else(|| PluginError::invalid("nothing there can be scrolled"))
    }
}

/// Moves what is in an area by so much, as far as it goes, with its scroll bars.
fn scroll_by(area: &Node, known: &Known, across: f64, down: f64) -> bool {
    let inner: Vec<_> = known.children.iter().filter_map(Node::know).filter(|child| child.role != "AXScrollBar").collect();
    let whole = |low: fn(&Area) -> f64, high: fn(&Area) -> f64| {
        inner.iter().map(|child| high(&child.area)).fold(f64::MIN, f64::max)
            - inner.iter().map(|child| low(&child.area)).fold(f64::MAX, f64::min)
    };
    let scroll = |bar, distance: f64, hidden: f64| {
        let bar = area.child(bar);
        let place = bar.as_ref().and_then(|bar| bar.know()?.number);
        bar.zip(place).is_some_and(|(bar, place)| {
            let goal = (place + distance / hidden).clamp(0.0, 1.0);
            distance != 0.0 && hidden > 0.0 && goal != place && bar.set_number(goal)
        })
    };
    let (width, height) = (known.area.right - known.area.left, known.area.bottom - known.area.top);
    let is_across = scroll("AXHorizontalScrollBar", across, whole(|area| area.left, |area| area.right) - width);
    scroll("AXVerticalScrollBar", down, whole(|area| area.top, |area| area.bottom) - height) || is_across
}

/// By the names of ARIA; empty for what only holds others.
fn role(known: &Known) -> &'static str {
    match (&*known.role, &*known.subrole) {
        (_, "AXSearchField") => "searchbox",
        (_, "AXSwitch") => "switch",
        (_, "AXTabButton") => "tab",
        (_, "AXDialog" | "AXSystemDialog" | "AXApplicationDialog" | "AXApplicationAlertDialog") | ("AXSheet", _) => "dialog",
        ("AXButton" | "AXMenuButton", _) => "button",
        ("AXCheckBox", _) => "checkbox",
        ("AXRadioButton", _) => "radio",
        ("AXRadioGroup", _) => "radiogroup",
        ("AXTabGroup", _) => "tablist",
        ("AXPopUpButton" | "AXComboBox", _) => "combobox",
        ("AXTextField" | "AXTextArea", _) => "textbox",
        ("AXStaticText", _) => "text",
        ("AXHeading", _) => "heading",
        ("AXLink", _) => "link",
        ("AXImage", _) => "img",
        ("AXDisclosureTriangle", _) => "button",
        ("AXSlider", _) => "slider",
        ("AXIncrementor", _) => "spinbutton",
        ("AXProgressIndicator" | "AXBusyIndicator", _) => "progressbar",
        ("AXMenu", _) => "menu",
        ("AXMenuItem", _) => "menuitem",
        ("AXTable", _) => "table",
        ("AXOutline", _) => "tree",
        ("AXList", _) => "list",
        ("AXRow", _) => "row",
        ("AXCell", _) => "cell",
        ("AXToolbar", _) => "toolbar",
        ("AXWindow", _) => "window",
        ("AXWebArea", _) => "document",
        _ => "",
    }
}

#[derive(Default)]
struct Look {
    known: HashMap<Node, Known>,
    screen: Screen,
    seen: Vec<Node>,
    used: Option<Node>,
    /// The dialogs that have to be closed first.
    modal: Vec<usize>,
}

impl Look {
    /// `clip` is what can be seen of whatever is around it.
    fn take_in(&mut self, node: Node, parent: Option<usize>, clip: Option<Area>, depth: usize) {
        // What another process draws has to be asked for on its own.
        let known = self.known.remove(&node).or_else(|| {
            self.known.extend(node.know_all());
            self.known.remove(&node)
        });
        let Some(mut known) = known.filter(|known| known.role != "AXScrollBar") else { return };
        // The system calls every window a dialog while the app is hidden.
        let role = match role(&known) {
            "dialog" if known.can_shrink(&self.known) => "window",
            "" if known.role == "AXGroup" && parent.is_some_and(|parent| self.screen.elements[parent].role == "list") => {
                "listitem"
            }
            role => role,
        };
        let is_menu = role == "menu";
        // Menus and sheets go beyond the window they belong to.
        let clip = clip.filter(|_| !is_menu && known.role != "AXSheet").unwrap_or(known.area);
        let area = meet(&known.area, &clip);
        let is_text = role == "text" || known.role == "AXTextArea";
        let is_editable = matches!(role, "textbox" | "searchbox") || known.role == "AXComboBox";
        let is_checkable = matches!(role, "checkbox" | "radio" | "switch");
        let label = [&known.description, &known.title].into_iter().find(|name| !name.is_empty()).cloned();
        let label = label.filter(|_| !is_text).unwrap_or_else(|| match &*known.subrole {
            "AXCloseButton" => "Close".into(),
            "AXMinimizeButton" => "Minimize".into(),
            "AXFullScreenButton" | "AXZoomButton" => "Zoom".into(),
            _ if known.role == "AXDisclosureTriangle" => if known.number == Some(0.0) { "Expand" } else { "Collapse" }.into(),
            _ => String::new(),
        });
        let text = match known.number.filter(|_| !is_checkable && role != "button") {
            Some(number) => number.to_string(),
            None if is_text && known.value.is_empty() => known.title,
            None => known.value,
        };
        // Windows and rows say so whenever something around or in them has the focus.
        let has_focus = known.is_focused && !matches!(&*known.role, "AXWindow" | "AXCell" | "AXRow");
        let is_focused = self.used.as_ref().map_or(has_focus, |used| *used == node);
        let index = self.screen.elements.len();
        if known.role == "AXSheet" || known.is_modal {
            self.modal.push(index);
        }
        self.screen.elements.push(Element {
            parent,
            window: 0,
            role: role.into(),
            text,
            label,
            placeholder: known.placeholder,
            id: known.id,
            area,
            is_visible: !area.is_empty(),
            is_enabled: known.is_enabled != Some(false),
            is_checked: known.number.filter(|_| is_checkable).map(|number| number == 1.0),
            is_selected: known.is_selected,
            is_focused,
            is_editable,
            is_secret: known.subrole == "AXSecureTextField",
            is_scrollable: known.role == "AXScrollArea",
            ..Element::default()
        });
        // Web pages say so as well as the field in them, once the app is in front.
        let mut around = parent.filter(|_| is_focused);
        while let Some(outer) = around {
            self.screen.elements[outer].is_focused = false;
            around = self.screen.elements[outer].parent;
        }
        let narrows = matches!(&*known.role, "AXScrollArea" | "AXWindow" | "AXSheet") || is_menu;
        let clip = if narrows { area } else { clip };
        if known.children.len() >= ax::MOST_CHILDREN
            && let Some(rows) = node.visible_rows()
        {
            known.children = rows.into_iter().chain(node.child("AXHeader")).collect();
        }
        self.seen.push(node);
        if depth < DEEPEST {
            known.children.into_iter().for_each(|child| self.take_in(child, Some(index), Some(clip), depth + 1));
        }
        // Pages also call what can be clicked by the text in it, which would be found twice.
        let (outer, inner) = self.screen.elements[index..].split_first_mut().expect("it was just put there");
        if matches!(&*outer.role, "" | "listitem")
            && inner.iter().any(|inner| inner.role == "text" && inner.text == outer.shown())
        {
            outer.label.clear();
            outer.text.clear();
        }
    }

    /// Whoever uses the app cannot get at what is behind a dialog, and neither can tests.
    fn cover(&mut self) {
        const EVERYWHERE: Area = Area { left: f64::MIN, top: f64::MIN, right: f64::MAX, bottom: f64::MAX };
        let screen = &self.screen;
        let window_of = |element: usize| screen.around(element).last().unwrap_or(element);
        let is_behind = |element: usize, dialog: usize| {
            let is_in_it = element == dialog || screen.around(element).any(|outer| outer == dialog);
            // A sheet belongs to one window, and the others still work.
            !is_in_it && (window_of(dialog) == dialog || window_of(element) == window_of(dialog))
        };
        // The one in front is not behind those it came after.
        let is_covered = |element: usize| {
            let mut dialogs = self.modal.iter().filter(|dialog| window_of(**dialog) == **dialog).take(1);
            let mut sheets = self.modal.iter().filter(|dialog| window_of(**dialog) != **dialog);
            dialogs.any(|dialog| is_behind(element, *dialog)) || sheets.any(|sheet| is_behind(element, *sheet))
        };
        let covered: Vec<_> = (0..screen.elements.len()).filter(|element| is_covered(*element)).collect();
        if !covered.is_empty() {
            self.screen.windows.push(EVERYWHERE);
        }
        covered.into_iter().for_each(|element| self.screen.elements[element].window = 1);
    }
}

impl Driver for App {
    const TOUCHES_PLACES: bool = false;

    async fn look(&self) -> Result<Screen> {
        let Look { mut screen, seen, .. } = loop {
            let (windows, used, root) = (self.windows().await?, self.used.lock().unwrap().clone(), self.root.clone());
            let look = move || {
                let mut look = Look { used, ..Look::default() };
                windows.into_iter().for_each(|window| look.take_in(window, None, None, 0));
                look.cover();
                // An app that ends meanwhile answers nothing more, which looks as if all had gone.
                root.windows().map(|_| look)
            };
            if let Some(look) = spawn_blocking(look).await.map_err(PluginError::internal)? {
                break look;
            }
            sleep(PAUSE).await;
        };
        if screen.elements.iter().any(|element| element.role == "document") {
            self.keeper.has_a_page();
        }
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
        let pid = self.pid;
        let show = move || {
            let around = || std::iter::once(element).chain(screen.around(element)).filter_map(|element| nodes.get(element));
            let Some(wanted) = around().next().and_then(Node::know) else { return Ok(false) };
            if around().any(|node| node.can("AXScrollToVisible") && node.perform("AXScrollToVisible")) {
                let is_of_page = || around().filter_map(Node::know).any(|known| known.role == "AXWebArea");
                let moves = || around().next().is_some_and(|node| node.comes_from(&wanted.area));
                if !ax::is_on_screen(pid) && is_of_page() && !moves() {
                    return Err(PluginError::invalid(
                        "this web page scrolls smoothly, which it only does where it can be seen; \
                         desktopOptions: { shown: true } puts it on the screen",
                    ));
                }
                return Ok(true);
            }
            Ok(around().skip(1).any(|area| {
                area.know().is_some_and(|known| {
                    let (from, to) = (known.area.middle(), wanted.area.middle());
                    known.role == "AXScrollArea" && scroll_by(area, &known, to.x - from.x, to.y - from.y)
                })
            }))
        };
        spawn_blocking(show).await.map_err(PluginError::internal)?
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
        let nodes = self.last_seen().at(*from, finger.on);
        let is_slider = nodes.iter().position(|node| node.know().is_some_and(|known| known.role == "AXSlider"));
        *self.used.lock().unwrap() = is_slider.map(|at| nodes[at].clone());
        if is_slider.is_some() {
            return Ok(true);
        }
        let knows = |node: &Node, role| node.know().filter(|known| known.role == role);
        let menu = match &*nodes {
            [item, menu, owner, ..]
                if knows(item, "AXMenuItem").is_some_and(|item| item.children.is_empty()) && knows(menu, "AXMenu").is_some() =>
            {
                Some((menu.clone(), owner.clone()))
            }
            _ => None,
        };
        let mouse = self.mouse(&nodes);
        let point = *from;
        let touch = move || {
            let is = |node: &Node, role| node.know().is_some_and(|known| known.role == role);
            // The names in the columns of a file panel are fields, but a click chooses the file.
            if nodes.iter().any(|node| is(node, "AXBrowser"))
                && let Some(steps) = nodes.windows(2).find(|steps| is(&steps[1], "AXList"))
                && steps[1].choose(&steps[0])
            {
                return Ok(None);
            }
            for node in &nodes {
                let Some(known) = node.know() else { continue };
                let takes_text = matches!(&*known.role, "AXTextField" | "AXTextArea" | "AXComboBox");
                let is_row = matches!(&*known.role, "AXRow" | "AXCell");
                if takes_text {
                    // Some can be written to without ever having the focus.
                    let has_focus = node.turn_on("AXFocused") && node.know().is_some_and(|known| known.is_focused);
                    // That of a page may do something when it is clicked, such as open a calendar. Without the focus, it would
                    // also choose all its text.
                    let is_of_page = nodes.iter().any(|node| is(node, "AXWebArea"));
                    if is_of_page && node.can("AXPress") && !node.perform("AXPress") {
                        mouse?.click(point, 1);
                    }
                    return Ok((!has_focus).then(|| node.clone()));
                }
                if (node.can("AXPress") && node.perform("AXPress")) || (is_row && node.turn_on("AXSelected")) {
                    return Ok(None);
                }
            }
            mouse?.click(point, 1);
            Ok(None)
        };
        if let Some(used) = act(touch).await? {
            *self.used.lock().unwrap() = used?;
        }
        if let Some((menu, owner)) = menu {
            self.closes(menu, owner).await?;
        }
        Ok(true)
    }

    async fn double_touch(&self, finger: &Finger) -> Result<bool> {
        let [(point, _), ..] = &*finger.path else { return Ok(true) };
        let nodes = self.last_seen().at(*point, finger.on);
        self.mouse(&nodes)?.click(*point, 2).then_some(true).ok_or_else(|| {
            PluginError::internal("this version of macOS has no way to double click in an app that is not in front")
        })
    }

    async fn drag(&self, finger: &Finger) -> Result<bool> {
        let [(from, _), ..] = &*finger.path else { return Ok(true) };
        self.look().await?;
        let mouse = self.mouse(&self.last_seen().at(*from, finger.on))?;
        let path = finger.path.clone();
        let root = self.root.clone();
        let drag = move || (mouse.drag(&path), root.windows().is_some());
        let (is_sure, answers) = spawn_blocking(drag).await.map_err(PluginError::internal)?;
        // An app that hands something to other apps waits for the pointer, which is not ours to move.
        if !answers {
            return Err(PluginError::invalid(
                "the app began to drag something that other apps can take, which only the real pointer can drop",
            ));
        }
        is_sure.then_some(true).ok_or_else(|| {
            PluginError::invalid("the app let go of what was dragged on the way, so it is not known where it was dropped")
        })
    }

    async fn type_text(&self, text: &str) -> Result<()> {
        let listener = self.listener().await?;
        for letter in text.chars() {
            let Key { code, flags, text } = Key::typed(letter);
            ax::press_key(listener, code, flags, &text);
        }
        Ok(())
    }

    async fn set_text(&self, text: &str) -> Result<()> {
        let node = self.focused().await?.ok_or_else(|| PluginError::invalid("nothing has the focus"))?;
        let text = text.to_owned();
        let set = move || {
            let refused = || PluginError::invalid("this does not take a text");
            if node.know().and_then(|known| known.number).is_none() {
                return node.set_text(&text).then_some(()).ok_or_else(refused);
            }
            let goal = text.parse().ok().filter(|goal: &f64| goal.is_finite()).ok_or_else(refused)?;
            if node.set_number(goal) && node.comes_to(goal) {
                return Ok(());
            }
            match node.step_to(goal) {
                Some(end) if (end - goal).abs() < 1e-9 => Ok(()),
                Some(end) => Err(PluginError::invalid(format!("this moves in steps, and came to {end} instead of {goal}"))),
                None => Err(refused()),
            }
        };
        spawn_blocking(set).await.map_err(PluginError::internal)?
    }

    async fn hide_keyboard(&self) -> Result<bool> {
        Ok(true)
    }

    async fn press(&self, key: &str) -> Result<()> {
        // The menu that does this in an app only works while the app is in front.
        if matches!(key, "Meta+a" | "ControlOrMeta+a")
            && let Some(node) = self.focused().await?
            && spawn_blocking(move || node.select_all()).await.map_err(PluginError::internal)?
        {
            return Ok(());
        }
        if let Some(key @ ("c" | "x" | "v")) = key.strip_prefix("Meta+").or_else(|| key.strip_prefix("ControlOrMeta+"))
            && self.use_clipboard(key).await?
        {
            return Ok(());
        }
        let Key { code, flags, text } = Key::parse(key)?;
        ax::press_key(self.listener().await?, code, flags, &text);
        Ok(())
    }

    async fn picture(&self) -> Result<Vec<u8>> {
        let pid = self.pid;
        let front = spawn_blocking(move || ax::front(pid, ANSWERS_WITHIN).or_else(|| ax::some_front(pid)))
            .await
            .map_err(PluginError::internal)?;
        let front = front.ok_or_else(|| PluginError::invalid("the app has no window"))?;
        let file = self.log.with_extension("png");
        let taken = Command::new("/usr/sbin/screencapture")
            .args(["-x", "-o", "-t", "png", "-l", &front.window.to_string()])
            .arg(&file)
            .output();
        let said = taken.await.map_err(PluginError::internal)?;
        let picture = tokio::fs::read(&file).await;
        let _ = tokio::fs::remove_file(&file).await;
        picture.map_err(|_| {
            let said = String::from_utf8_lossy(&said.stderr).trim().to_owned();
            PluginError::invalid(format!(
                "no picture of the window ({said}); System Settings › Privacy & Security › Screen Recording has to allow it"
            ))
        })
    }
}
