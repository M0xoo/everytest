//! A running app: what its windows show, and how they are used.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use everytest_app_sdk::{Area, Driver, Finger, Point, Screen};
use everytest_plugin_sdk::{ErrorCode, PluginError, Result};
use tokio::{
    task::spawn_blocking,
    time::{Instant, sleep, timeout},
};

use super::{
    display::{Button, Display, SIZE, Window},
    home::Home,
    keys::Key,
    look::{Look, Meant, around},
    node::{self, Apps, Node, role, state},
    picture,
    process::Process,
};
use crate::{
    film::{Camera, Picture},
    start::Start,
};

/// How long an app may take until it shows a window.
const STARTS_WITHIN: Duration = Duration::from_secs(30);
/// How long it may show a window without a word about what is in it.
const SPEAKS_WITHIN: Duration = Duration::from_secs(5);
const ENDS_WITHIN: Duration = Duration::from_secs(2);
/// How long an app may take to open a menu.
const OPENS_WITHIN: Duration = Duration::from_secs(1);
/// Not all toolkits tell of every change.
const PAUSE: Duration = Duration::from_millis(50);
const SHORT_PAUSE: Duration = Duration::from_millis(5);
/// How far one step of the wheel moves things, more or less.
const WHEEL_STEP: f64 = 50.0;

pub struct App {
    process: Process,
    home: Home,
    apps: Apps,
    log: PathBuf,
    /// What the last look found.
    seen: Mutex<Arc<Look>>,
    /// What was used last, if it is something that takes a value.
    used: Mutex<Option<Node>>,
}

fn has_no_place() -> PluginError {
    PluginError::invalid("Wayland does not tell where this is; use it with keys, or on X11")
}

impl App {
    pub async fn start(start: Start<'_>) -> Result<Self> {
        let home = Home::new(start.display).await?;
        let process = Process::start(&start, &home.surroundings)?;
        let app = Self {
            process,
            home,
            apps: Apps::default(),
            log: start.log.to_owned(),
            seen: Mutex::default(),
            used: Mutex::default(),
        };
        let end = Instant::now() + STARTS_WITHIN;
        let mut shown_since = None;
        while app.look().await?.elements.is_empty() && Instant::now() < end {
            if !app.on_display(|display| display.windows()).await?.is_empty()
                && shown_since.get_or_insert_with(Instant::now).elapsed() > SPEAKS_WITHIN
            {
                return Err(PluginError::invalid(
                    "the app shows a window but does not say what is in it; tests see what screen readers do, so its toolkit has \
                     to support AT-SPI, as GTK, Qt and web views do",
                ));
            }
            let changes = *app.home.changes.borrow();
            app.wait(changes, PAUSE).await?;
        }
        Ok(app)
    }

    pub async fn stop(&self, _may_start_again: bool) {
        self.process.signal(libc::SIGTERM);
        self.wait_for_end().await;
        self.process.signal(libc::SIGKILL);
    }

    async fn wait_for_end(&self) {
        let gone = async {
            while self.process.ended().is_none() {
                sleep(SHORT_PAUSE).await;
            }
        };
        let _ = timeout(ENDS_WITHIN, gone).await;
    }

    /// Why the app is not there any more, if it is not.
    pub fn farewell(&self) -> Option<String> {
        self.process.farewell()
    }

    pub fn logs(&self) -> String {
        std::fs::read(&self.log).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
    }

    pub async fn clipboard(&self) -> Result<String> {
        self.on_display(Display::clipboard).await
    }

    pub async fn set_clipboard(&self, text: &str) -> Result<()> {
        let text = text.to_owned();
        self.on_display(move |display| display.set_clipboard(text)).await
    }

    /// Films the whole display, which is there for this app only.
    pub fn camera(&self) -> Camera {
        let display = self.home.display.clone();
        Box::new(move || {
            let (width, height) = (SIZE.0.into(), SIZE.1.into());
            Ok(Picture { width, height, colors: display.picture()? })
        })
    }

    async fn on_display<T: Send + 'static>(&self, act: impl FnOnce(&Display) -> Result<T> + Send + 'static) -> Result<T> {
        let display = self.home.display.clone();
        spawn_blocking(move || act(&display)).await.map_err(PluginError::internal)?
    }

    fn last_seen(&self) -> Arc<Look> {
        Arc::clone(&self.seen.lock().unwrap())
    }

    /// Brings the window of an element to the front, as whoever wants to use it would.
    async fn raise(&self, meant: Meant) -> Result<()> {
        let Some(window) = meant.window else { return Ok(()) };
        self.on_display(move |display| {
            let front = display.windows()?.into_iter().find(|window| !window.is_popup);
            if front.is_some_and(|front| front.id != window) { display.raise(window) } else { Ok(()) }
        })
        .await
    }

    /// Clicks an element of the last look, or only a place.
    async fn click(&self, on: Option<usize>, point: Point, button: Button, times: usize) -> Result<()> {
        let seen = self.last_seen();
        if let Some(on) = on {
            let meant = seen.meant[on];
            self.raise(meant).await?;
            if meant.is_lost {
                if button != Button::Left {
                    return Err(has_no_place());
                }
                return self.use_unplaced(&seen, on).await;
            }
        }
        self.on_display(move |display| display.click(point, button, times)).await
    }

    /// Uses something that nobody says the place of: an entry of a menu or list that GTK 4 opened on Wayland.
    async fn use_unplaced(&self, seen: &Look, on: usize) -> Result<()> {
        let entry = std::iter::once(on).chain(seen.screen.around(on)).find(|element| {
            matches!(&*seen.screen.elements[*element].role, "button" | "checkbox" | "menuitem" | "option" | "radio")
        });
        let Some(entry) = entry else { return Err(has_no_place()) };
        let wanted = &seen.told.nodes[seen.meant[entry].node];
        if wanted.role != role::LIST_ITEM {
            return node::use_it(&self.home.bus, &wanted.object).await?.then_some(()).ok_or_else(has_no_place);
        }
        // The entries of a list only do what they are for with a key.
        let entries = seen.screen.elements.iter().filter(|element| element.role == "option").count();
        for key in std::iter::repeat_n("ArrowDown", entries).chain(std::iter::repeat_n("ArrowUp", entries)) {
            let screen = self.look().await?;
            let now = self.last_seen();
            let focused = screen.elements.iter().position(|element| element.is_focused);
            if focused.is_some_and(|focused| now.told.nodes[now.meant[focused].node].object == wanted.object) {
                return self.press("Enter").await;
            }
            self.press(key).await?;
            self.wait(screen.changes, PAUSE).await?;
        }
        Err(has_no_place())
    }

    /// Chooses something in the menu bar, once it is there and can be used.
    pub async fn choose(&self, path: Vec<String>, end: Instant) -> Result<()> {
        loop {
            match self.choose_now(&path).await {
                Err(error) if error.code != ErrorCode::Closed && Instant::now() < end => sleep(PAUSE).await,
                done => return done,
            }
        }
    }

    async fn choose_now(&self, path: &[String]) -> Result<()> {
        let is_entry = |look: &Look, element: usize| {
            let about = &look.screen.elements[element];
            about.role == "menuitem" && about.is_visible && about.window == 0
        };
        self.look().await?;
        let mut seen = self.last_seen();
        let is_in_bar = |element: usize| seen.screen.around(element).any(|outer| seen.screen.elements[outer].role == "menubar");
        let mut entries: Vec<_> =
            (0..seen.meant.len()).filter(|element| is_entry(&seen, *element) && is_in_bar(*element)).collect();
        if entries.is_empty() {
            return Err(PluginError::invalid("the app has no menu bar"));
        }
        for (depth, name) in path.iter().enumerate() {
            let chosen = match self.entry(&seen, &entries, name) {
                Ok(chosen) => chosen,
                Err(error) => {
                    // The menus on the way are closed again.
                    for _ in 0..depth {
                        self.press("Escape").await?;
                    }
                    return Err(error);
                }
            };
            let object = |look: &Look, element: usize| look.told.nodes[look.meant[element].node].object.clone();
            let before: Vec<_> =
                (0..seen.meant.len()).filter(|element| is_entry(&seen, *element)).map(|element| object(&seen, element)).collect();
            self.click(Some(chosen), seen.screen.elements[chosen].area.middle(), Button::Left, 1).await?;
            if depth + 1 == path.len() {
                return Ok(());
            }
            let end = Instant::now() + OPENS_WITHIN;
            loop {
                let changes = self.look().await?.changes;
                seen = self.last_seen();
                let is_new = |element: &usize| is_entry(&seen, *element) && !before.contains(&object(&seen, *element));
                entries = (0..seen.meant.len()).filter(is_new).collect();
                if !entries.is_empty() || Instant::now() >= end {
                    break;
                }
                self.wait(changes, PAUSE).await?;
            }
        }
        Err(PluginError::invalid("menu() needs the names on the way"))
    }

    fn entry(&self, seen: &Look, entries: &[usize], name: &str) -> Result<usize> {
        let names: Vec<_> = entries.iter().map(|entry| seen.screen.name_of(*entry)).collect();
        let found = names.iter().position(|known| known == name).ok_or_else(|| {
            let there: Vec<_> = names.iter().filter(|name| !name.is_empty()).map(|name| format!("{name:?}")).collect();
            PluginError::invalid(format!("the menu has no {name:?}; it has {}", there.join(", ")))
        })?;
        if !seen.screen.elements[entries[found]].is_enabled {
            return Err(PluginError::invalid("this menu item is disabled"));
        }
        Ok(entries[found])
    }

    /// Opens the menu of an element of the last look.
    pub async fn open_menu(&self, element: usize) -> Result<()> {
        let point = self.last_seen().screen.elements[element].area.middle();
        self.click(Some(element), point, Button::Right, 1).await
    }

    /// What has the focus, or what was used last and takes a value.
    async fn focused(&self) -> Result<Option<Node>> {
        let used = self.used.lock().unwrap().clone();
        if used.is_some() {
            return Ok(used);
        }
        let screen = self.look().await?;
        let seen = self.last_seen();
        let focused = screen.elements.iter().position(|element| element.is_focused);
        Ok(focused.map(|element| seen.told.nodes[seen.meant[element].node].clone()))
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.log);
    }
}

impl Driver for App {
    async fn look(&self) -> Result<Screen> {
        let changes = *self.home.changes.borrow();
        if let Some(farewell) = self.farewell() {
            return Err(PluginError::closed(farewell));
        }
        let told = self.apps.read(&self.home.bus).await?;
        let windows: Vec<Window> = self.on_display(Display::windows).await?;
        // One that ends leaves the bus before the system says that it ended.
        if self.apps.forget_lost(&self.home.bus).await? {
            self.wait_for_end().await;
        }
        if let Some(farewell) = self.farewell() {
            return Err(PluginError::closed(farewell));
        }
        let mut look = Look::new(told, &windows, matches!(self.home.display, Display::Wayland(_)));
        look.screen.changes = changes;
        if let Some(used) = &*self.used.lock().unwrap() {
            let is_used = |meant: &Meant| look.told.nodes[meant.node].object == used.object;
            for (element, meant) in look.screen.elements.iter_mut().zip(&look.meant) {
                element.is_focused = is_used(meant);
            }
        }
        let screen = look.screen.clone();
        *self.seen.lock().unwrap() = Arc::new(look);
        Ok(screen)
    }

    async fn wait(&self, changes: u64, limit: Duration) -> Result<()> {
        let mut news = self.home.changes.subscribe();
        let _ = timeout(limit.min(PAUSE), news.wait_for(|now| *now != changes)).await;
        Ok(())
    }

    async fn show(&self, element: usize) -> Result<bool> {
        let seen = self.last_seen();
        node::show(&self.home.bus, &seen.told.nodes[seen.meant[element].node].object).await
    }

    async fn touch(&self, finger: &Finger) -> Result<bool> {
        let [(from, _), rest @ ..] = &*finger.path else { return Ok(true) };
        let from = *from;
        if let Some((to, _)) = rest.last() {
            #[expect(clippy::cast_possible_truncation, reason = "a wheel has few steps")]
            let steps = |distance: f64| (distance / WHEEL_STEP).round() as i32;
            let (across, down) = (steps(from.x - to.x), steps(from.y - to.y));
            return self
                .on_display(move |display| {
                    display.point_at(from)?;
                    display.wheel(across, down)
                })
                .await
                .map(|()| true);
        }
        let used = finger.on.and_then(|on| {
            let seen = self.last_seen();
            let is_slider = matches!(&*seen.screen.elements[on].role, "slider");
            is_slider.then(|| seen.told.nodes[seen.meant[on].node].clone())
        });
        // A click would already move a slider.
        if let Some(used) = used {
            node::take_focus(&self.home.bus, &used.object).await?;
            *self.used.lock().unwrap() = Some(used);
            return Ok(true);
        }
        *self.used.lock().unwrap() = None;
        if finger.held.is_zero() {
            return self.click(finger.on, from, Button::Left, 1).await.map(|()| true);
        }
        let held = finger.held;
        self.on_display(move |display| {
            display.point_at(from)?;
            display.button(Button::Left, true)?;
            std::thread::sleep(held);
            display.button(Button::Left, false)
        })
        .await
        .map(|()| true)
    }

    async fn double_touch(&self, finger: &Finger) -> Result<bool> {
        let [(point, _), ..] = &*finger.path else { return Ok(true) };
        self.click(finger.on, *point, Button::Left, 2).await.map(|()| true)
    }

    async fn drag(&self, finger: &Finger) -> Result<bool> {
        let path = finger.path.clone();
        self.on_display(move |display| {
            let since = std::time::Instant::now();
            for (step, (point, at)) in path.iter().enumerate() {
                std::thread::sleep(at.saturating_sub(since.elapsed()));
                display.point_at(*point)?;
                if step == 0 {
                    display.button(Button::Left, true)?;
                }
            }
            display.button(Button::Left, false)
        })
        .await
        .map(|()| true)
    }

    async fn type_text(&self, text: &str) -> Result<()> {
        let keys: Vec<_> = text.chars().map(Key::typed).collect();
        self.on_display(move |display| keys.iter().try_for_each(|key| display.press(key))).await
    }

    async fn set_text(&self, text: &str) -> Result<()> {
        let takes_none = || PluginError::invalid("this does not take a text");
        let node = self.focused().await?.ok_or_else(|| PluginError::invalid("nothing has the focus"))?;
        if matches!(node.role, role::SLIDER | role::SPIN_BUTTON) {
            let number = text.parse().map_err(|_| takes_none())?;
            return node::set_number(&self.home.bus, &node.object, number).await?.then_some(()).ok_or_else(takes_none);
        }
        if !node.is(state::EDITABLE) {
            return Err(takes_none());
        }
        // Pages only hear of what a keyboard does.
        if !node.is_web && node::set_text(&self.home.bus, &node.object, text).await? {
            return Ok(());
        }
        self.press("Control+a").await?;
        if text.is_empty() { self.press("Delete").await } else { self.type_text(text).await }
    }

    async fn hide_keyboard(&self) -> Result<bool> {
        Ok(true)
    }

    async fn press(&self, key: &str) -> Result<()> {
        let key = Key::parse(key)?;
        self.on_display(move |display| {
            if !key.closes() {
                return display.press(&key);
            }
            // Closing windows is up to whoever places them.
            let front = display.windows()?.into_iter().find(|window| !window.is_popup);
            front.map_or(Ok(()), |front| display.close(front.id))
        })
        .await
    }

    async fn picture(&self) -> Result<Vec<u8>> {
        let screen = self.look().await?;
        let areas = screen.elements.iter().filter(|element| element.is_visible).map(|element| element.area);
        let area: Area = areas.reduce(|one, other| around(&one, &other)).unwrap_or_default();
        self.on_display(move |display| picture::encode(&display.picture()?, &area)).await
    }
}
