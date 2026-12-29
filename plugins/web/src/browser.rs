//! A browser window as the screen of an app.

use std::{
    collections::HashMap,
    env, fs,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use everytest_app_sdk::{Area, Driver, Element, Finger, Point, Screen};
use everytest_chromium::{Chromium, LoadState, Page, PageId, Session, State, World};
use everytest_plugin_sdk::{ErrorCode, Events, Json, Plugin, PluginError, Result, Shot, from_json, to_json};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep, timeout_at};

const LOOK: &str = include_str!("look.js");
const WAIT: &str = include_str!("wait.js");
const CHOOSE: &str = include_str!("choose.js");
const SET_DATE: &str = include_str!("set_date.js");
/// Where an element is that shows a frame, of all of those in its document, and where its content begins.
const PLACE: &str = "function () {
    const style = getComputedStyle(this);
    const { x, y } = this.getBoundingClientRect();
    return {
        at: [...document.querySelectorAll('iframe, frame')].indexOf(this),
        x: x + this.clientLeft + parseFloat(style.paddingLeft),
        y: y + this.clientTop + parseFloat(style.paddingTop),
    };
}";

/// A document that takes longer to come up, or to say what is on it.
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);
const LOADS_WITHIN: Duration = Duration::from_secs(30);
const LOOKS_AGAIN_AFTER: Duration = Duration::from_millis(20);
/// Changes in other frames than the main one are not told.
const LOOKS_AT_FRAMES_EVERY: Duration = Duration::from_millis(50);
/// Two clicks within this are a double click.
/// Options have a place far away from everything, as the browser shows them outside of the page.
const OPTIONS: f64 = 100_000.0;
const OPTION: Point = Point { x: 100.0, y: 20.0 };
/// Less of an element than this does not count as seen.
const SEEN: f64 = 0.1;

pub struct Browser {
    chromium: Arc<Chromium>,
    session: Session,
    /// The page that was set up like a window of ours.
    current: tokio::sync::Mutex<Option<PageId>>,
    /// The selectors that tests asked for.
    selectors: Mutex<Vec<String>>,
    touched: Mutex<Option<Instant>>,
    filmed: tokio::sync::Mutex<Option<PageId>>,
}

#[derive(Deserialize)]
struct Seen {
    changes: u64,
    width: f64,
    height: f64,
    elements: Vec<Told>,
}

#[derive(Deserialize)]
struct Told {
    parent: Option<usize>,
    role: String,
    text: String,
    placeholder: String,
    label: String,
    id: String,
    area: [f64; 4],
    option: Option<u32>,
    frame: Option<i64>,
    enabled: bool,
    checked: Option<bool>,
    selected: bool,
    focused: bool,
    editable: bool,
    css: Vec<String>,
}

#[derive(Deserialize)]
struct Place {
    at: i64,
    x: f64,
    y: f64,
}

/// What the documents of a page say, by their frames.
struct Documents {
    seen: HashMap<String, Seen>,
    /// The frames in a frame, with where they are in it.
    inner: HashMap<String, Vec<(Place, String)>>,
}

impl Documents {
    /// Adds what is in a frame, in the place of the element that shows it.
    fn add(&self, frame: &str, corner: Point, outer: Option<usize>, elements: &mut Vec<Element>) {
        let Some(seen) = self.seen.get(frame) else { return };
        let mut places = Vec::with_capacity(seen.elements.len());
        for told in &seen.elements {
            let [left, top, right, bottom] = told.area;
            let area = match told.option {
                Some(option) => {
                    let top = OPTIONS + f64::from(option) * OPTION.y;
                    Area { left: OPTIONS, top, right: OPTIONS + OPTION.x, bottom: top + OPTION.y }
                }
                None => Area { left: corner.x + left, top: corner.y + top, right: corner.x + right, bottom: corner.y + bottom },
            };
            let index = elements.len();
            places.push(index);
            elements.push(Element {
                parent: told.parent.map(|parent| places[parent]).or(outer),
                role: told.role.clone(),
                text: told.text.clone(),
                placeholder: told.placeholder.clone(),
                label: told.label.clone(),
                id: told.id.clone(),
                area,
                is_enabled: told.enabled,
                is_checked: told.checked,
                is_selected: told.selected,
                is_focused: told.focused,
                is_editable: told.editable,
                css: told.css.clone(),
                ..Element::default()
            });
            let inner = self.inner.get(frame).into_iter().flatten().find(|(place, _)| Some(place.at) == told.frame);
            if let Some((place, inner)) = inner {
                self.add(inner, Point { x: corner.x + place.x, y: corner.y + place.y }, Some(index), elements);
            }
        }
    }
}

/// How much of an area is within the window, from 0 to 1.
fn share(area: &Area, window: Point) -> f64 {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    if width == 0.0 && height == 0.0 {
        return 0.0;
    }
    // What has no height, but shows something all the same, counts.
    if width == 0.0 || height == 0.0 || area.left >= OPTIONS {
        return 1.0;
    }
    let across = (area.right.min(window.x) - area.left.max(0.0)).max(0.0);
    let down = (area.bottom.min(window.y) - area.top.max(0.0)).max(0.0);
    let covers = area.left <= 0.0 && area.top <= 0.0 && area.right >= window.x && area.bottom >= window.y;
    if covers { 1.0 } else { across * down / (width * height) }
}

/// Something can be seen if enough of it is in the window, or something in it can be.
fn mark_visible(elements: &mut [Element], window: Point) {
    for index in (0..elements.len()).rev() {
        elements[index].is_visible |= share(&elements[index].area, window) >= SEEN;
        if elements[index].is_visible
            && let Some(parent) = elements[index].parent
        {
            elements[parent].is_visible = true;
        }
    }
}

/// `1990-02-11` for that, and for `02/11/1990` or `02111990`.
fn date(text: &str) -> Option<String> {
    let is_date = |text: &str| {
        let parts: Vec<_> = text.split('-').map(str::len).collect();
        parts == [4, 2, 2] && text.chars().all(|letter| letter.is_ascii_digit() || letter == '-')
    };
    if is_date(text) {
        return Some(text.to_owned());
    }
    let digits: String = text.chars().filter(|letter| !matches!(letter, '/' | '-' | '.' | ' ')).collect();
    let is_plain = digits.len() == 8 && digits.bytes().all(|digit| digit.is_ascii_digit());
    is_plain.then(|| format!("{}-{}-{}", &digits[4..], &digits[..2], &digits[2..4]))
}

impl Browser {
    pub async fn open(chromium: &Arc<Chromium>, viewport: &Value, events: Events) -> Result<Self> {
        let config = to_json(&json!({ "settings": { "viewport": viewport } }))?;
        let session = chromium.open(Some(&config), events).await?;
        Ok(Self {
            chromium: Arc::clone(chromium),
            session,
            current: tokio::sync::Mutex::default(),
            selectors: Mutex::default(),
            touched: Mutex::default(),
            filmed: tokio::sync::Mutex::default(),
        })
    }

    pub fn is_there(&self) -> bool {
        self.session.newest_page().is_some()
    }

    pub async fn close(&self) -> Result<()> {
        self.chromium.close(&self.session).await
    }

    /// Looks for these selectors too from now on.
    pub fn look_for(&self, target: &Value) {
        match target {
            Value::Object(fields) => {
                if let Some(css) = fields.get("css").and_then(Value::as_str) {
                    let mut selectors = self.selectors.lock().unwrap();
                    if !selectors.iter().any(|known| known == css) {
                        selectors.push(css.to_owned());
                    }
                }
                fields.values().for_each(|value| self.look_for(value));
            }
            Value::Array(items) => items.iter().for_each(|item| self.look_for(item)),
            _ => {}
        }
    }

    fn touched(&self) {
        *self.touched.lock().unwrap() = Some(Instant::now());
    }

    /// The window that was opened last, which is the one in front.
    async fn page(&self) -> Result<(PageId, Arc<Page>)> {
        let (id, page) = self.session.newest_page().ok_or_else(|| PluginError::closed("the browser window is closed"))?;
        let mut current = self.current.lock().await;
        if current.replace(id) != Some(id) && id > 0 {
            self.session.set_up(&page).await?;
        }
        Ok((id, page))
    }

    /// Has the browser plugin do something with the page.
    pub async fn act(&self, action: &str, mut params: Value) -> Result<Json> {
        params["page"] = self.page().await?.0.into();
        self.chromium.call(&self.session, action, Some(&*to_json(&params)?)).await
    }

    /// Calls a function in a document, apart from the scripts of the page. Nothing if the document went away.
    async fn ask<T: DeserializeOwned>(&self, page: &Page, frame: &str, function: &str, given: Value) -> Result<Option<T>> {
        let answer = page.run(World::Injected, frame, function, given, Instant::now() + ANSWERS_WITHIN).await?;
        answer.map(|answer| from_json(Some(&*answer))).transpose()
    }

    /// Calls a function in one document after the other, until one answers `true`.
    async fn ask_any(&self, function: &str, given: &Value) -> Result<bool> {
        let (_, page) = self.page().await?;
        for (frame, _) in page.frames() {
            if self.ask(&page, &frame, function, given.clone()).await? == Some(true) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// What all documents say, unless the main one is just being replaced.
    async fn documents(&self, page: &Page) -> Result<Option<Documents>> {
        let selectors = json!([{ "value": *self.selectors.lock().unwrap() }]);
        let root = page.root();
        let Some(Some(main)) = self.ask::<Option<Seen>>(page, &root, LOOK, selectors.clone()).await? else { return Ok(None) };
        let mut documents = Documents { seen: HashMap::from([(root, main)]), inner: HashMap::new() };
        for (frame, parent) in page.frames() {
            let Some(parent) = parent else { continue };
            // One that is just loading, or on its way out, has nothing to show.
            let Ok(Some(Some(seen))) = self.ask::<Option<Seen>>(page, &frame, LOOK, selectors.clone()).await else { continue };
            let Ok(place) = page.ask_owner::<Place>(&parent, &frame, PLACE).await else { continue };
            documents.seen.insert(frame.clone(), seen);
            documents.inner.entry(parent).or_default().push((place, frame));
        }
        Ok(Some(documents))
    }

    /// Opens an address, and follows where it leads. One that never finishes loading is taken as it is.
    pub async fn go(&self, address: &str) -> Result<()> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Navigated {
            loader_id: Option<String>,
            error_text: Option<String>,
        }
        self.touched();
        let end = Instant::now() + LOADS_WITHIN;
        let (_, page) = self.page().await?;
        let before = page.tab.state.borrow().main().loader.clone();
        let Ok(answer) = timeout_at(end, page.send("Page.navigate", json!({ "url": address }))).await else { return Ok(()) };
        let navigated: Navigated = from_json(Some(&*answer?))?;
        if let Some(error) = navigated.error_text {
            return Err(PluginError::invalid(format!("cannot open {address}: {error}")));
        }
        // Without a loader the document stayed the same, as when only the hash changed.
        if navigated.loader_id.is_none() {
            return Ok(());
        }
        let is_there =
            |page: &State| !page.main().navigating && page.main().loader != before && page.main().reached(LoadState::Load);
        match page.wait(end, String::new, is_there).await {
            Err(PluginError { code: ErrorCode::Timeout, .. }) => Ok(()),
            outcome => outcome,
        }
    }

    pub async fn back(&self) -> Result<()> {
        self.touched();
        self.act("traverse", json!({ "delta": -1 })).await.map(drop)
    }

    /// Moves what the window shows by parts of its size.
    pub async fn scroll(&self, x: f64, y: f64) -> Result<()> {
        const SCROLL: &str = "(x, y) => {
            const isDrawn = !!document.querySelector('flutter-view, flt-glass-pane, [flt-renderer]');
            // Half a pixel is rounded the same way in both directions, so that back is as far as there.
            const part = (share, size) => Math.sign(share) * Math.round(Math.abs(share) * size);
            const [left, top] = [part(x, innerWidth), part(y, innerHeight)];
            if (!isDrawn) scrollBy({ left, top, behavior: 'instant' });
            return isDrawn ? [innerWidth / 2, innerHeight / 2, left, top] : null;
        }";
        self.touched();
        let (_, page) = self.page().await?;
        let given = json!([{ "value": x }, { "value": y }]);
        // Flutter draws the whole page itself, and only knows the wheel.
        if let Some(Some([across, down, left, top])) = self.ask::<Option<[f64; 4]>>(&page, &page.root(), SCROLL, given).await? {
            self.act("mouse_move", json!({ "x": across, "y": down })).await?;
            self.act("wheel", json!({ "x": left, "y": top })).await?;
        }
        Ok(())
    }

    /// Forgets what the pages of an address stored.
    pub async fn clear(&self, address: &str) -> Result<()> {
        let Some((scheme, rest)) = address.split_once("://") else { return Ok(()) };
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let (_, page) = self.page().await?;
        let origin = json!({ "origin": format!("{scheme}://{host}"), "storageTypes": "all" });
        page.send("Storage.clearDataForOrigin", origin).await.map(drop)
    }

    pub async fn set_color_scheme(&self, scheme: &str) -> Result<()> {
        self.act("emulate", json!({ "settings": { "media": { "features": { "prefers-color-scheme": scheme } } } }))
            .await
            .map(drop)
    }

    pub async fn color_scheme(&self) -> Result<&'static str> {
        let (_, page) = self.page().await?;
        let asked = "() => matchMedia('(prefers-color-scheme: dark)').matches";
        let is_dark = self.ask(&page, &page.root(), asked, json!([])).await? == Some(true);
        Ok(if is_dark { "dark" } else { "light" })
    }

    /// Every click counts by itself, however soon it follows another: a page never hears of a double click from Maestro.
    async fn click(&self, point: Point, held: Duration) -> Result<()> {
        // What is further down has to come into the window first.
        const REACH: &str = "(y) => {
            if (y >= 0 && y <= innerHeight) return 0;
            const before = scrollY;
            scrollBy({ top: y - Math.floor(innerHeight / 2), behavior: 'instant' });
            return scrollY - before;
        }";
        let (_, page) = self.page().await?;
        let moved: Option<f64> = self.ask(&page, &page.root(), REACH, json!([{ "value": point.y }])).await?;
        let point = Point { y: point.y - moved.unwrap_or_default(), ..point };
        self.act("mouse_move", json!({ "x": point.x, "y": point.y })).await?;
        self.act("mouse_down", json!({ "count": 1 })).await?;
        sleep(held).await;
        match self.act("mouse_up", json!({ "count": 1 })).await {
            // What was clicked can close the window.
            Err(_) if page.is_closed() => Ok(()),
            outcome => outcome.map(drop),
        }
    }
}

impl Driver for Browser {
    async fn look(&self) -> Result<Screen> {
        let end = Instant::now() + ANSWERS_WITHIN;
        loop {
            let (_, page) = self.page().await?;
            let documents = match self.documents(&page).await {
                Ok(Some(documents)) => documents,
                Err(error) if !page.is_closed() || Instant::now() >= end => return Err(error),
                _ if Instant::now() >= end => return Err(PluginError::timeout("the page has nothing on it")),
                _ => {
                    sleep(LOOKS_AGAIN_AFTER).await;
                    continue;
                }
            };
            let main = &documents.seen[&page.root()];
            let size = Point { x: main.width, y: main.height };
            let mut elements = Vec::new();
            documents.add(&page.root(), Point::default(), None, &mut elements);
            mark_visible(&mut elements, size);
            return Ok(Screen {
                changes: main.changes,
                title: page.url(),
                elements,
                size: Some(size),
                in_order: true,
                ..Screen::default()
            });
        }
    }

    async fn wait(&self, changes: u64, limit: Duration) -> Result<()> {
        let (_, page) = self.page().await?;
        let limit = if page.frames().len() > 1 { limit.min(LOOKS_AT_FRAMES_EVERY) } else { limit };
        let given = json!([{ "value": changes }, { "value": limit.as_millis() }]);
        let begun = Instant::now();
        let answer = self.ask::<()>(&page, &page.root(), WAIT, given).await;
        // A document that is going away says nothing.
        if !matches!(answer, Ok(Some(()))) && !limit.is_zero() {
            sleep(LOOKS_AGAIN_AFTER.min(limit).saturating_sub(begun.elapsed())).await;
        }
        Ok(())
    }

    async fn touch(&self, finger: &Finger) -> Result<bool> {
        self.touched();
        let Some((start, _)) = finger.path.first() else { return Ok(true) };
        if start.x >= OPTIONS && start.y >= OPTIONS {
            let option = json!([{ "value": ((start.y - OPTIONS) / OPTION.y).floor() }]);
            return self.ask_any(CHOOSE, &option).await.map(|_| true);
        }
        // Maestro only knows whole pixels.
        let whole = |point: &Point| Point { x: point.x.floor(), y: point.y.floor() };
        if finger.path.len() == 1 {
            return self.click(whole(start), finger.held).await.map(|()| true);
        }
        let (_, page) = self.page().await?;
        let touch = |kind: &str, point: Option<&Point>| {
            let points: Vec<_> = point.iter().map(|point| json!({ "x": point.x, "y": point.y })).collect();
            page.send("Input.dispatchTouchEvent", json!({ "type": kind, "touchPoints": points }))
        };
        touch("touchStart", Some(&whole(start))).await?;
        sleep(finger.held).await;
        let begun = Instant::now();
        for (point, at) in &finger.path[1..] {
            tokio::time::sleep_until(begun + *at).await;
            touch("touchMove", Some(&whole(point))).await?;
        }
        touch("touchEnd", None).await.map(|_| true)
    }

    async fn type_text(&self, text: &str) -> Result<()> {
        self.touched();
        if let Some(date) = date(text)
            && self.ask_any(SET_DATE, &json!([{ "value": date }])).await?
        {
            return Ok(());
        }
        for letter in text.chars() {
            let key = if letter == '\n' { "Enter".to_owned() } else { letter.to_string() };
            // As on a keyboard with American letters.
            let is_shifted = letter.is_ascii_uppercase() || "~!@#$%^&*()_+{}|:\"<>?".contains(letter);
            let key = if is_shifted { format!("Shift+{key}") } else { key };
            // Not every letter has a key.
            if letter.is_ascii() {
                self.act("press", json!({ "key": key })).await?;
            } else {
                self.act("insert_text", json!({ "text": key })).await?;
            }
        }
        Ok(())
    }

    async fn set_text(&self, text: &str) -> Result<()> {
        self.touched();
        self.act("press", json!({ "key": "ControlOrMeta+a" })).await?;
        if text.is_empty() {
            return self.press("Backspace").await;
        }
        self.act("insert_text", json!({ "text": text })).await.map(drop)
    }

    async fn erase(&self, count: usize) -> Result<bool> {
        for _ in 0..count {
            self.press("Backspace").await?;
        }
        Ok(true)
    }

    async fn hide_keyboard(&self) -> Result<bool> {
        Ok(true)
    }

    async fn press(&self, key: &str) -> Result<()> {
        self.touched();
        self.act("press", json!({ "key": key })).await.map(drop)
    }

    fn idle(&self) -> Duration {
        self.touched.lock().unwrap().map_or(Duration::ZERO, |touched| touched.elapsed())
    }

    async fn picture(&self) -> Result<Vec<u8>> {
        #[derive(Deserialize)]
        struct Taken {
            data: String,
        }
        let Taken { data } = from_json(Some(&*self.act("screenshot", json!({})).await?))?;
        STANDARD.decode(data).map_err(PluginError::internal)
    }

    /// Films the page that is open now.
    async fn film(&self, shot: Shot) -> Result<()> {
        const LONGEST: f64 = 800.0;
        self.end_film(None).await?;
        let window = self.look().await?.size.ok_or_else(|| PluginError::internal("the window has no size"))?;
        let scale = (LONGEST / window.x.max(window.y)).min(1.0);
        let (width, height) = (shot.width.unwrap_or(window.x * scale), shot.height.unwrap_or(window.y * scale));
        let page = self.page().await?.0;
        self.act("film", json!({ "width": width as u64, "height": height as u64 })).await?;
        *self.filmed.lock().await = Some(page);
        Ok(())
    }

    fn film_type(&self) -> &'static str {
        "webm"
    }

    async fn end_film(&self, to: Option<&Path>) -> Result<()> {
        let Some(page) = self.filmed.lock().await.take() else { return Ok(()) };
        let unwanted = env::temp_dir().join(format!("everytest-web-{}-{page}.webm", std::process::id()));
        let asked = to_json(&json!({ "page": page, "path": to.unwrap_or(&unwanted) }))?;
        self.chromium.call(&self.session, "save_film", Some(&*asked)).await?;
        if to.is_none() {
            let _ = fs::remove_file(&unwanted);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_dates() {
        assert_eq!(date("02111990").as_deref(), Some("1990-02-11"));
        assert_eq!(date("02/11/1990").as_deref(), Some("1990-02-11"));
        assert_eq!(date("1990-02-11").as_deref(), Some("1990-02-11"));
        assert_eq!(date("Potato"), None);
        assert_eq!(date("1234567"), None);
    }

    #[test]
    fn sees_what_is_in_the_window() {
        let window = Point { x: 100.0, y: 100.0 };
        let element = |parent, top: f64, height: f64| Element {
            parent,
            area: Area { left: 0.0, top, right: 100.0, bottom: top + height },
            ..Element::default()
        };
        let mut elements =
            [element(None, 500.0, 10.0), element(Some(0), 50.0, 10.0), element(None, 95.0, 100.0), element(None, 90.0, 100.0)];
        mark_visible(&mut elements, window);
        assert_eq!(elements.map(|element| element.is_visible), [true, true, false, true]);
    }
}
