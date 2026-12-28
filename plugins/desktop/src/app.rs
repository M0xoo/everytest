//! A running app: what its windows show, and how they are used.

use std::{
    collections::HashMap,
    fs::File,
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    sync::Mutex,
    time::Duration,
};

use everytest_app_sdk::{Area, Driver, Element, Finger, Point, Screen};
use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    process::{Child, Command},
    task::spawn_blocking,
    time::{Instant, sleep, timeout},
};

use crate::{
    ax::{self, Known, Node},
    keys::Key,
};

/// How long an app may take until it shows a window.
const STARTS_WITHIN: Duration = Duration::from_secs(30);
const ENDS_WITHIN: Duration = Duration::from_secs(2);
/// How long to wait before looking again.
const PAUSE: Duration = Duration::from_millis(15);
/// Deeper than any app goes that has no mistake in what it tells.
const DEEPEST: usize = 100;

pub struct App {
    pid: i32,
    root: Node,
    log: PathBuf,
    child: Mutex<Child>,
    /// What the last look found, in the order of its elements.
    seen: Mutex<Vec<Node>>,
    /// What was used last, if it is something that takes a value but never the focus.
    used: Mutex<Option<Node>>,
}

pub struct Start<'a> {
    pub program: &'a Path,
    pub args: &'a [String],
    pub env: &'a HashMap<String, String>,
    pub directory: &'a Path,
    pub log: PathBuf,
}

impl App {
    pub async fn start(start: Start<'_>) -> Result<Self> {
        let Start { program, args, env, directory, log } = start;
        let told = |error| PluginError::invalid(format!("cannot start {}: {error}", program.display()));
        let out = File::create(&log).map_err(told)?;
        let child = Command::new(program)
            .args(args)
            .envs(env)
            .current_dir(directory)
            .stdin(Stdio::null())
            .stdout(out.try_clone().map_err(told)?)
            .stderr(out)
            .kill_on_drop(true)
            .spawn()
            .map_err(told)?;
        let pid =
            child.id().and_then(|pid| i32::try_from(pid).ok()).ok_or_else(|| PluginError::closed("the app ended at once"))?;
        let (seen, used) = (Mutex::default(), Mutex::default());
        let app = Self { pid, root: Node::app(pid), log, child: Mutex::new(child), seen, used };
        let end = Instant::now() + STARTS_WITHIN;
        while app.windows().await?.is_empty() && Instant::now() < end {
            sleep(PAUSE).await;
        }
        // Apps that draw with Chromium only describe their pages to those who ask.
        app.root.turn_on("AXManualAccessibility");
        Ok(app)
    }

    pub async fn stop(&self) {
        // SAFETY: only asks a process to end; that it is still ours is what `child` stands for.
        unsafe { libc::kill(self.pid, libc::SIGTERM) };
        let gone = async {
            while self.ended().is_none() {
                sleep(PAUSE).await;
            }
        };
        if timeout(ENDS_WITHIN, gone).await.is_err() {
            let _ = self.child.lock().unwrap().start_kill();
        }
    }

    fn ended(&self) -> Option<ExitStatus> {
        self.child.lock().unwrap().try_wait().ok().flatten()
    }

    /// Why the app is not there any more, if it is not.
    pub fn farewell(&self) -> Option<String> {
        let status = self.ended()?;
        Some(match status.signal() {
            Some(signal) => format!("The app crashed with signal {signal}"),
            None => format!("The app ended with exit code {}", status.code().unwrap_or_default()),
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
    pub async fn choose(&self, path: Vec<String>) -> Result<()> {
        let root = self.root.clone();
        let choose = move || {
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
            at.perform("AXPress").then_some(()).ok_or_else(|| PluginError::internal("the app did not take it"))
        };
        spawn_blocking(choose).await.map_err(PluginError::internal)?
    }

    /// What is at a point, from the inside out.
    fn at(&self, screen: &Screen, point: Point) -> Vec<Node> {
        let seen = self.seen.lock().unwrap();
        let has_point = |element: &&usize| screen.elements[**element].is_visible && screen.elements[**element].area.has(point);
        let elements: Vec<_> = (0..screen.elements.len()).collect();
        let is_in_menu = |element: &&usize| screen.around(**element).any(|outer| screen.elements[outer].role == "menu");
        // An open menu is in front of what comes after it.
        let found = || elements.iter().rev().filter(has_point);
        let Some(inner) = found().find(is_in_menu).or_else(|| found().next()) else { return Vec::new() };
        std::iter::once(*inner).chain(screen.around(*inner)).filter_map(|element| seen.get(element).cloned()).collect()
    }

    pub async fn open_menu(&self, point: Point) -> Result<()> {
        self.use_first(point, &["AXShowMenu"]).await?.map(drop).ok_or_else(|| PluginError::invalid("nothing there has a menu"))
    }

    /// Does the first of `actions` that something at the point can do.
    async fn use_first(&self, point: Point, actions: &'static [&'static str]) -> Result<Option<Node>> {
        let nodes = self.at(&self.look().await?, point);
        let act = move || {
            nodes.into_iter().find(|node| {
                let known = node.actions();
                actions.iter().any(|action| known.iter().any(|name| name == action) && node.perform(action))
            })
        };
        spawn_blocking(act).await.map_err(PluginError::internal)
    }

    async fn focused(&self) -> Result<Option<Node>> {
        let screen = self.look().await?;
        let focused = screen.elements.iter().position(|element| element.is_focused);
        Ok(focused.and_then(|element| self.seen.lock().unwrap().get(element).cloned()))
    }

    async fn scroll(&self, from: Point, to: Point) -> Result<()> {
        let nodes = self.at(&self.look().await?, from);
        let (across, down) = (from.x - to.x, from.y - to.y);
        let is_across = across.abs() > down.abs();
        let distance = if is_across { across } else { down };
        let scroll = move || {
            for area in nodes {
                let Some(known) = area.know().filter(|known| known.role == "AXScrollArea") else { continue };
                let bar = area.child(if is_across { "AXHorizontalScrollBar" } else { "AXVerticalScrollBar" });
                let place = bar.as_ref().and_then(|bar| bar.know()?.number);
                let areas = || known.children.iter().filter_map(Node::know).map(|child| child.area);
                let (shown, whole) = if is_across {
                    (
                        known.area.right - known.area.left,
                        areas().map(|area| area.right).fold(f64::MIN, f64::max)
                            - areas().map(|area| area.left).fold(f64::MAX, f64::min),
                    )
                } else {
                    (
                        known.area.bottom - known.area.top,
                        areas().map(|area| area.bottom).fold(f64::MIN, f64::max)
                            - areas().map(|area| area.top).fold(f64::MAX, f64::min),
                    )
                };
                if let (Some(bar), Some(place)) = (bar, place)
                    && whole > shown
                    && bar.set_number((place + distance / (whole - shown)).clamp(0.0, 1.0))
                {
                    return true;
                }
                let action = match (is_across, distance > 0.0) {
                    (true, true) => "AXScrollRightByPage",
                    (true, false) => "AXScrollLeftByPage",
                    (false, true) => "AXScrollDownByPage",
                    (false, false) => "AXScrollUpByPage",
                };
                if area.perform(action) {
                    return true;
                }
            }
            false
        };
        let scrolled = spawn_blocking(scroll).await.map_err(PluginError::internal)?;
        scrolled.then_some(()).ok_or_else(|| PluginError::invalid("nothing there can be scrolled"))
    }
}

/// By the names of ARIA; empty for what only holds others.
fn role(known: &Known) -> &'static str {
    match (&*known.role, &*known.subrole) {
        (_, "AXSearchField") => "searchbox",
        (_, "AXSwitch") => "switch",
        (_, "AXTabButton") => "tab",
        (_, "AXDialog" | "AXSystemDialog") | ("AXSheet", _) => "dialog",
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

fn meet(one: &Area, other: &Area) -> Area {
    Area {
        left: one.left.max(other.left),
        top: one.top.max(other.top),
        right: one.right.min(other.right),
        bottom: one.bottom.min(other.bottom),
    }
}

struct Look {
    screen: Screen,
    seen: Vec<Node>,
    used: Option<Node>,
}

impl Look {
    /// `clip` is what can be seen of whatever is around it.
    fn take_in(&mut self, node: Node, parent: Option<usize>, clip: Option<Area>, depth: usize) {
        let Some(known) = node.know().filter(|known| known.role != "AXScrollBar") else { return };
        let role = role(&known);
        let is_menu = role == "menu";
        // A menu goes beyond the window it belongs to.
        let clip = clip.filter(|_| !is_menu).unwrap_or(known.area);
        let area = meet(&known.area, &clip);
        let is_text = role == "text" || known.role == "AXTextArea";
        let is_editable = matches!(role, "textbox" | "searchbox") || known.role == "AXComboBox";
        let is_checkable = matches!(role, "checkbox" | "radio" | "switch");
        let label = [&known.description, &known.title].into_iter().find(|name| !name.is_empty()).cloned();
        let label = label.filter(|_| !is_text).unwrap_or_else(|| match &*known.subrole {
            "AXCloseButton" => "Close".into(),
            "AXMinimizeButton" => "Minimize".into(),
            "AXFullScreenButton" | "AXZoomButton" => "Zoom".into(),
            _ => String::new(),
        });
        let text = match known.number.filter(|_| !is_checkable) {
            Some(number) => number.to_string(),
            None if is_text && known.value.is_empty() => known.title,
            None => known.value,
        };
        // A window says so whenever something in it has the focus.
        let has_focus = known.is_focused && known.role != "AXWindow";
        let is_focused = self.used.as_ref().map_or(has_focus, |used| *used == node);
        let index = self.screen.elements.len();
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
        });
        self.seen.push(node);
        let narrows = matches!(&*known.role, "AXScrollArea" | "AXWindow") || is_menu;
        let clip = if narrows { area } else { clip };
        if depth < DEEPEST {
            known.children.into_iter().for_each(|child| self.take_in(child, Some(index), Some(clip), depth + 1));
        }
    }
}

impl Driver for App {
    async fn look(&self) -> Result<Screen> {
        let windows = self.windows().await?;
        let used = self.used.lock().unwrap().clone();
        let look = move || {
            let mut look = Look { screen: Screen::default(), seen: Vec::new(), used };
            windows.into_iter().for_each(|window| look.take_in(window, None, None, 0));
            look
        };
        let Look { mut screen, seen, .. } = spawn_blocking(look).await.map_err(PluginError::internal)?;
        screen.title = screen.elements.first().map(|window| window.label.clone()).unwrap_or_default();
        screen.windows.extend(screen.elements.first().map(|window| window.area));
        *self.seen.lock().unwrap() = seen;
        Ok(screen)
    }

    async fn wait(&self, _: u64, limit: Duration) -> Result<()> {
        sleep(PAUSE.min(limit)).await;
        Ok(())
    }

    async fn touch(&self, finger: &Finger) -> Result<bool> {
        let [(from, _), rest @ ..] = &*finger.path else { return Ok(true) };
        if let Some((to, _)) = rest.last() {
            return self.scroll(*from, *to).await.map(|()| true);
        }
        if !finger.held.is_zero() {
            return Err(PluginError::invalid("a mouse does not press long; openMenu() opens the menu of something"));
        }
        let screen = self.look().await?;
        let nodes = self.at(&screen, *from);
        let is_slider = nodes.iter().position(|node| node.know().is_some_and(|known| known.role == "AXSlider"));
        *self.used.lock().unwrap() = is_slider.map(|at| nodes[at].clone());
        if is_slider.is_some() {
            return Ok(true);
        }
        let (pid, point) = (self.pid, *from);
        let act = move || {
            for node in nodes {
                let Some(known) = node.know() else { continue };
                let takes_text = matches!(&*known.role, "AXTextField" | "AXTextArea" | "AXComboBox");
                let is_row = matches!(&*known.role, "AXRow" | "AXCell");
                let is_done = if takes_text {
                    node.turn_on("AXFocused")
                } else {
                    node.actions().iter().any(|action| action == "AXPress") && node.perform("AXPress")
                };
                if is_done || (is_row && node.turn_on("AXSelected")) {
                    return;
                }
            }
            ax::click_at(pid, point);
        };
        spawn_blocking(act).await.map_err(PluginError::internal)?;
        Ok(true)
    }

    async fn type_text(&self, text: &str) -> Result<()> {
        for letter in text.chars() {
            let Key { code, flags, text } = Key::typed(letter);
            ax::press_key(self.pid, code, flags, &text);
        }
        Ok(())
    }

    async fn set_text(&self, text: &str) -> Result<()> {
        let node = self.focused().await?.ok_or_else(|| PluginError::invalid("nothing has the focus"))?;
        let text = text.to_owned();
        let set = move || match node.know().and_then(|known| known.number) {
            Some(_) => text.parse().is_ok_and(|number| node.set_number(number)),
            None => node.set_text(&text),
        };
        let is_set = spawn_blocking(set).await.map_err(PluginError::internal)?;
        is_set.then_some(()).ok_or_else(|| PluginError::invalid("this does not take a text"))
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
        let Key { code, flags, text } = Key::parse(key)?;
        ax::press_key(self.pid, code, flags, &text);
        Ok(())
    }

    async fn picture(&self) -> Result<Vec<u8>> {
        let window = ax::window_numbers(self.pid).into_iter().next();
        let window = window.ok_or_else(|| PluginError::invalid("the app has no window"))?;
        let file = self.log.with_extension("png");
        let taken = Command::new("/usr/sbin/screencapture")
            .args(["-x", "-o", "-t", "png", "-l", &window.to_string()])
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
