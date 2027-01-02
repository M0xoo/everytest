//! What is on the screen of a device and how to touch it, through a helper that runs there.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use everytest_app_sdk::{Area, Driver, Element, Finger, Lock, Screen};
use everytest_plugin_sdk::{PluginError, Result, Shot};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    process::Child,
    sync::Mutex,
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};

use crate::{
    adb::{self, Adb, Said},
    keys,
    ports::Ports,
    quoted,
    refusals::explained,
    settings::{self, FOLDER, Hold},
};

/// Built from `device/` by `device/build.sh`.
const HELPER: &[u8] = include_bytes!("../device/device.dex");

pub struct Device {
    pub adb: Adb,
    helper: Mutex<Option<Helper>>,
    /// How often a test took it, to know whether one did since.
    uses: Mutex<u64>,
    /// Whether another run kept it for longer than anyone waits.
    is_held: AtomicBool,
    /// The packages of the apps it has, by their file and what was in it.
    installed: Mutex<HashMap<PathBuf, (String, String)>>,
    /// What keeps it set up for tests.
    hold: Mutex<Option<Hold>>,
    /// Only for a real device.
    ports: Mutex<Option<Ports>>,
    /// What films the screen right now, and since when.
    film: Mutex<Option<(Instant, JoinHandle<Result<adb::Output>>)>>,
    /// When something was last done to it.
    touched: std::sync::Mutex<Option<Instant>>,
    /// Only there if it was started for the tests.
    pub emulator: Option<Emulator>,
}

/// Where a video is on the device until it is over.
const FILM: &str = "/data/local/tmp/everytest-settings/film.mp4";
/// The longest side of a video, unless someone asks for another. Emulators encode it on the processor.
const FILM_SIDE: f64 = 1280.0;
const FILM_ENDS_WITHIN: Duration = Duration::from_secs(20);
/// One that ends sooner can be without a single picture.
const SHORTEST_FILM: Duration = Duration::from_secs(1);

/// Goes to the keyboard while there is one, and not to the app.
const BACK: i32 = 4;
/// What is about to get the focus did so by then.
const STILL_FOR: Duration = Duration::from_millis(100);
const MOVES_AT_MOST: Duration = Duration::from_secs(1);
const KEYBOARD_COMES_WITHIN: Duration = Duration::from_secs(1);
/// Its app may have to be started for it.
const KEYBOARD_OPENS_WITHIN: Duration = Duration::from_secs(10);
const KEYBOARD_GOES_WITHIN: Duration = Duration::from_secs(2);

/// Android lets one program at a time look at the screen and touch it. A session that has nothing to do for this long lets
/// others do so.
const LETS_GO_AFTER: Duration = Duration::from_secs(2);
/// Another session has let go by then, unless it is in use.
const COMES_FREE_WITHIN: Duration = Duration::from_secs(5);

/// One that was started here.
pub struct Emulator {
    pub _process: Child,
    pub _lock: Lock,
}

struct Helper {
    lines: BufReader<TcpStream>,
    /// It stops when this is closed.
    _shell: TcpStream,
}

fn hash(content: &[u8]) -> String {
    Sha1::digest(content).iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Helper {
    async fn start(adb: &Adb) -> Result<Self> {
        let name = format!("everytest-{}", std::process::id());
        let path = format!("{FOLDER}/{name}.dex");
        adb.push(HELPER, &path).await?;
        // The folder is there for others to read.
        let folder = std::env::current_dir().unwrap_or_default();
        let folder = quoted(&folder.display().to_string());
        let command = format!("shell,v2,raw:CLASSPATH={path} exec app_process / everytest.Device {name} {folder} 2>&1");
        let mut shell = adb.open(&command).await?;
        let mut told = Vec::new();
        while !String::from_utf8_lossy(&told).contains("ready") {
            match adb::said(&mut shell).await? {
                Said::Output(data) | Said::Error(data) => told.extend(data),
                Said::End(code) => {
                    let told = String::from_utf8_lossy(&told);
                    let told = if told.trim().is_empty() {
                        "another tool may be using its UI automation, which only one can at a time"
                    } else {
                        told.trim()
                    };
                    let serial = &adb.serial;
                    return Err(PluginError::internal(format!(
                        "the helper did not start on {serial} (exit code {code}): {told}"
                    )));
                }
            }
        }
        let stream = adb.open(&format!("localabstract:{name}")).await?;
        Ok(Self { lines: BufReader::new(stream), _shell: shell })
    }

    /// The folder of the run whose helper is on the device, if there is one.
    async fn other(adb: &Adb) -> Result<Option<String>> {
        let running = adb.run("ps -A -o ARGS").await?.stdout;
        let other = running.lines().find_map(|line| line.split_once("everytest.Device everytest-"));
        Ok(other.map(|(_, name)| name.split_once(' ').map_or("another folder", |(_, folder)| folder.trim()).to_owned()))
    }

    async fn ask(&mut self, message: &Value) -> std::io::Result<Value> {
        self.lines.get_mut().write_all(format!("{message}\n").as_bytes()).await?;
        let mut line = String::new();
        if self.lines.read_line(&mut line).await? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(serde_json::from_str(&line)?)
    }
}

impl Device {
    pub fn new(serial: String, emulator: Option<Emulator>) -> Self {
        Self {
            adb: Adb { serial },
            helper: Mutex::default(),
            uses: Mutex::default(),
            is_held: AtomicBool::default(),
            installed: Mutex::default(),
            hold: Mutex::default(),
            ports: Mutex::default(),
            film: Mutex::default(),
            touched: std::sync::Mutex::default(),
            emulator,
        }
    }

    /// Asks the helper, which is started when there is none.
    pub async fn ask(&self, message: Value) -> Result<Value> {
        let mut helper = self.helper.lock().await;
        let mut running = match helper.take() {
            Some(running) => running,
            None => self.start().await?,
        };
        // One that was given up on in the middle of an answer is not put back.
        let answer = running.ask(&message).await;
        let mut answer = answer.map_err(|error| PluginError::closed(format!("the helper on the device is gone: {error}")))?;
        *helper = Some(running);
        match answer["error"].as_str() {
            Some(error) => Err(PluginError::internal(explained(error).unwrap_or(error.to_owned()))),
            None => Ok(answer["ok"].take()),
        }
    }

    /// Returns once the gallery knows the picture or video at `path`.
    pub async fn show_in_gallery(&self, path: &str) -> Result<()> {
        self.ask(json!({ "do": "scan", "path": path })).await.map(drop)
    }

    /// Starts the helper, once another run that has nothing to do has let go of the device.
    async fn start(&self) -> Result<Helper> {
        let end = Instant::now() + COMES_FREE_WITHIN;
        let mut is_free = false;
        loop {
            let error = match Helper::start(&self.adb).await {
                Ok(helper) => {
                    self.is_held.store(false, Ordering::Relaxed);
                    return Ok(helper);
                }
                Err(error) => error,
            };
            let Some(folder) = Helper::other(&self.adb).await? else {
                // It may have let go just now.
                if std::mem::replace(&mut is_free, true) {
                    return Err(error);
                }
                continue;
            };
            // Only the first test waits.
            if self.is_held.load(Ordering::Relaxed) || Instant::now() >= end {
                self.is_held.store(true, Ordering::Relaxed);
                return Err(PluginError::internal(format!(
                    "{} is in use by the EveryTest session or run of {folder}; `everytest stop` in that folder ends a session",
                    self.adb.serial
                )));
            }
            sleep(Duration::from_millis(100)).await;
        }
    }

    /// Notes that a test has it.
    pub async fn is_taken(&self) {
        *self.uses.lock().await += 1;
    }

    /// How often a test took it so far.
    pub async fn uses(&self) -> u64 {
        *self.uses.lock().await
    }

    /// Stops the helper unless another test takes the device soon.
    pub async fn let_go(self: &Arc<Self>) {
        let device = Arc::clone(self);
        let before = device.uses().await;
        tokio::spawn(async move {
            sleep(LETS_GO_AFTER).await;
            let uses = device.uses.lock().await;
            if *uses == before {
                device.helper.lock().await.take();
            }
        });
    }

    /// Sets it up for tests, until [`restore`](Self::restore).
    pub async fn prepare(&self) -> Result<()> {
        let mut hold = self.hold.lock().await;
        if hold.as_ref().is_none_or(Hold::is_gone) {
            *hold = Some(Hold::take(&self.adb).await?);
        }
        if self.is_real() {
            settings::wake(&self.adb).await?;
        }
        Ok(())
    }

    /// Notes that something was just done to it.
    pub fn touched(&self) {
        *self.touched.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    async fn key(&self, code: i32, meta: i32) -> Result<()> {
        self.touched();
        self.ask(json!({ "do": "key", "code": code, "meta": meta })).await.map(drop)
    }

    /// The screen once nothing changes for a moment, or has not stopped to for a while.
    async fn still(&self) -> Result<Screen> {
        let end = Instant::now() + MOVES_AT_MOST;
        let mut screen = self.look().await?;
        loop {
            self.wait(screen.changes, STILL_FOR).await?;
            let next = self.look().await?;
            if next.changes == screen.changes || Instant::now() >= end {
                return Ok(next);
            }
            screen = next;
        }
    }

    async fn is_typing(&self) -> Result<bool> {
        let screen = self.still().await?;
        Ok(screen.keyboard.is_some() || screen.elements.iter().any(|element| element.is_focused && element.is_editable))
    }

    /// Whether the keyboard is shown, or not, before `limit` is over.
    async fn keyboard_is(&self, shown: bool, limit: Duration) -> Result<bool> {
        let end = Instant::now() + limit;
        loop {
            // The system says so first, and the keyboard itself later. It takes keys until then.
            let said = self.adb.run("dumpsys input_method | grep -c -E 'm(InputShown|WindowVisible)=true'").await?;
            if (said.stdout.trim() != "0") == shown {
                return Ok(true);
            }
            if Instant::now() >= end {
                return Ok(false);
            }
            sleep(Duration::from_millis(10)).await;
        }
    }

    /// Whether it is somebody's phone, and not a virtual device.
    pub fn is_real(&self) -> bool {
        !self.adb.serial.starts_with("emulator-")
    }

    /// Fails for an app that was on a real device before the tests.
    pub async fn is_for_tests(&self, package: &str, what: &str) -> Result<()> {
        if !self.is_real() || self.installed.lock().await.values().any(|(known, _)| known == package) {
            return Ok(());
        }
        let serial = &self.adb.serial;
        Err(PluginError::invalid(format!("{package} was on {serial} before the tests, which may not {what} it")))
    }

    /// Notes that the app is there for the tests, and goes with them, unless it was there before.
    async fn claim(&self, package: &str) -> Result<()> {
        let notes = format!(
            "grep -q '# app {package}$' before || {{ pm path {package} > /dev/null && echo theirs; }} || \
             remember 'app {package}' 'pm uninstall {package} || ! pm path {package}'"
        );
        if !settings::change(&self.adb, &notes, "true").await?.contains("theirs") {
            return Ok(());
        }
        Err(PluginError::invalid(format!(
            "{package} is on {} already, and installing it for a test would empty it. Uninstall it there, or test the one that is \
             there: androidOptions: {{ package: '{package}', keepData: true }}",
            self.adb.serial
        )))
    }

    /// Lets `localhost:port` on the device lead to this computer. Whoever had it before keeps it on a real device.
    pub async fn reverse(&self, port: u16) -> Result<()> {
        if self.is_real() {
            let mut ports = self.ports.lock().await;
            match self.adb.reversed(port).await? {
                Some(to) if to == format!("tcp:{port}") => return Ok(()),
                Some(to) => {
                    let why = format!("port {port} of {} leads to {to} already; see `adb reverse --list`", self.adb.serial);
                    return Err(PluginError::invalid(why));
                }
                None => {}
            }
            if ports.is_none() {
                *ports = Some(Ports::of(&self.adb)?);
            }
            if let Some(ports) = ports.as_mut() {
                ports.take(port).await?;
            }
        }
        self.adb.reverse(port).await
    }

    pub async fn restore(&self) {
        if self.is_real() {
            if let Some(ports) = self.ports.lock().await.take() {
                ports.end().await;
            }
            self.helper.lock().await.take();
            self.installed.lock().await.clear();
        }
        if let Some(hold) = self.hold.lock().await.take() {
            hold.end().await;
        }
    }

    /// Installs an app unless the device has exactly that, and answers its package.
    /// Has [`install`](Self::install) look again when someone else may have removed the app.
    pub async fn look_again(&self, file: &Path) -> Result<()> {
        let mut installed = self.installed.lock().await;
        if let Some((package, _)) = installed.get(file)
            && self.adb.run(&format!("pm path {package}")).await?.code != 0
        {
            installed.remove(file);
        }
        Ok(())
    }

    pub async fn install(&self, file: &Path) -> Result<String> {
        let content = tokio::fs::read(file).await;
        let content = content.map_err(|error| PluginError::invalid(format!("cannot read {}: {error}", file.display())))?;
        let digest = hash(&content);
        let mut installed = self.installed.lock().await;
        if let Some((package, _)) = installed.get(file).filter(|(_, known)| *known == digest) {
            return Ok(package.clone());
        }
        let (kept, mark) = (&format!("{FOLDER}/{digest}.apk"), "/data/local/tmp/everytest-installed");
        let known = self.adb.run(&format!("cat {mark}/{digest}")).await?;
        let package = known.stdout.trim().to_owned();
        let is_there = known.code == 0 && self.adb.run(&format!("pm path {package}")).await?.code == 0;
        let package = if is_there {
            package
        } else {
            self.adb.push(&content, kept).await?;
            let about = self.ask(json!({ "do": "about", "path": kept })).await?;
            let package = about.as_str().unwrap_or_default().to_owned();
            if self.is_real() {
                self.claim(&package).await?;
            }
            let said = self.adb.run(&format!("pm install -r -t -d {kept}")).await?;
            if said.code != 0 {
                let why = (said.stdout + &said.stderr).trim().to_owned();
                let why = explained(&why).unwrap_or(why);
                return Err(PluginError::invalid(format!("cannot install {}: {why}", file.display())));
            }
            // Whatever was there of this package is not any more.
            let forget = format!("mkdir -p {mark}; grep -lx {package} {mark}/* | xargs rm -f; echo {package} > {mark}/{digest}");
            let forget = if self.is_real() { "true" } else { &forget };
            self.adb.shell(&format!("{forget}; rm -f {kept}")).await?;
            package
        };
        installed.insert(file.to_owned(), (package.clone(), digest));
        Ok(package)
    }
}

/// The names of ARIA for what Android calls its elements.
fn role(told: &Value, is_checkable: bool) -> &'static str {
    let is = |flag: char| told["is"].as_str().is_some_and(|flags| flags.contains(flag));
    let has_text = !told["text"].is_null() || !told["label"].is_null();
    if is('t') {
        return "textbox";
    }
    if is('H') {
        return "heading";
    }
    if let Some(role) = told["role"].as_str() {
        let role = role.to_lowercase();
        let known = ["button", "link", "tab", "switch", "checkbox", "heading", "image", "list", "menu", "dialog", "slider"];
        if let Some(role) = known.into_iter().find(|known| role == *known) {
            return if role == "image" { "img" } else { role };
        }
    }
    if let Some("link" | "heading") = told["web"].as_str() {
        return if told["web"] == "link" { "link" } else { "heading" };
    }
    let class = told["class"].as_str().unwrap_or_default();
    match class.rsplit('.').next().unwrap_or_default() {
        "Button" | "ImageButton" | "FloatingActionButton" => "button",
        "CheckBox" | "CheckedTextView" => "checkbox",
        "Switch" | "SwitchCompat" | "ToggleButton" => "switch",
        "RadioButton" => "radio",
        "SeekBar" => "slider",
        "ProgressBar" => "progressbar",
        "Spinner" => "combobox",
        "ListView" | "RecyclerView" | "GridView" => "list",
        "Dialog" | "AlertDialog" => "dialog",
        _ if is_checkable => "checkbox",
        "ImageView" | "Image" if is('c') => "button",
        "ImageView" | "Image" if has_text => "img",
        _ if is('c') => "button",
        _ if told["text"].is_string() => "text",
        _ => "",
    }
}

fn add(told: &Value, window: usize, parent: Option<usize>, elements: &mut Vec<Element>) {
    let text = |name: &str| told[name].as_str().unwrap_or_default().to_owned();
    let is = |flag: char| told["is"].as_str().is_some_and(|flags| flags.contains(flag));
    let is_checkable = is('k');
    let shows_hint = is('h');
    let index = elements.len();
    elements.push(Element {
        parent,
        window,
        role: role(told, is_checkable).to_owned(),
        text: if shows_hint { String::new() } else { text("text") },
        label: text("label"),
        placeholder: if shows_hint && told["hint"].is_null() { text("text") } else { text("hint") },
        id: text("id"),
        area: area(&told["box"]),
        is_visible: is('v'),
        is_enabled: is('e'),
        is_checked: is_checkable.then(|| is('K')),
        is_selected: is('s'),
        is_focused: is('f'),
        is_editable: is('t'),
        is_secret: is('p'),
        is_scrollable: is('r'),
        ..Element::default()
    });
    for child in told["children"].as_array().into_iter().flatten() {
        add(child, window, Some(index), elements);
    }
}

fn area(sides: &Value) -> Area {
    let side = |index: usize| sides[index].as_f64().unwrap_or_default();
    Area { left: side(0), top: side(1), right: side(2), bottom: side(3) }
}

/// What the helper says is on the screen.
fn screen(told: &Value) -> Screen {
    let mut screen = Screen { changes: told["changes"].as_u64().unwrap_or_default(), ..Screen::default() };
    for window in told["windows"].as_array().into_iter().flatten() {
        let (root, title) = (&window["root"], window["title"].as_str().unwrap_or("without a title"));
        if root.is_null() {
            screen.silent.push(format!("the window {title:?} does not answer"));
            continue;
        }
        if let Some(lost @ 1..) = window["lost"].as_u64() {
            screen.silent.push(format!("{lost} elements of the window {title:?} do not answer"));
        }
        let index = screen.windows.len();
        if window["keyboard"] == true {
            screen.windows.push(area(&window["box"]));
            screen.keyboard = Some(index);
            continue;
        }
        screen.windows.push(area(&root["box"]));
        if window["active"] == true {
            root["package"].as_str().unwrap_or_default().clone_into(&mut screen.title);
        }
        add(root, index, None, &mut screen.elements);
    }
    screen
}

impl Driver for Device {
    /// Quicker than a person, but as far: the finger rests before it is lifted.
    const SCROLLS_IN: Duration = Duration::from_millis(80);

    async fn look(&self) -> Result<Screen> {
        let mut tries = 0;
        loop {
            match self.ask(json!({ "do": "look" })).await {
                // Android trips over itself now and then while an app opens its windows.
                Err(error) if error.message.contains("NullPointerException") && tries < 5 => tries += 1,
                seen => return Ok(screen(&seen?)),
            }
            sleep(Duration::from_millis(20)).await;
        }
    }

    async fn wait(&self, changes: u64, limit: Duration) -> Result<()> {
        self.ask(json!({ "do": "wait", "since": changes, "limit": limit.as_millis() })).await.map(drop)
    }

    async fn touch(&self, finger: &Finger) -> Result<bool> {
        self.touched();
        let path: Vec<_> = finger.path.iter().map(|(point, at)| json!([point.x, point.y, at.as_millis()])).collect();
        Ok(self.ask(json!({ "do": "touch", "path": path, "held": finger.held.as_millis() })).await? != false)
    }

    async fn hide_keyboard(&self) -> Result<bool> {
        // The app would get the key if the keyboard is about to go, and close what is on the screen.
        if self.keyboard_is(true, Duration::ZERO).await? {
            self.key(BACK, 0).await?;
        }
        Ok(true)
    }

    /// Waits for the keyboard that is about to open, as it loses some of the keys until then.
    async fn ready_for_keys(&self) -> Result<()> {
        let start = Instant::now();
        loop {
            let screen = self.look().await?;
            let is_typing = screen.elements.iter().any(|element| element.is_focused && element.is_editable);
            if screen.keyboard.is_some() || !is_typing || start.elapsed() >= KEYBOARD_OPENS_WITHIN {
                return Ok(());
            }
            // Not every field has one.
            if start.elapsed() >= KEYBOARD_COMES_WITHIN && !self.keyboard_is(true, Duration::ZERO).await? {
                return Ok(());
            }
            self.wait(screen.changes, STILL_FOR).await?;
        }
    }

    async fn type_text(&self, text: &str) -> Result<()> {
        self.touched();
        if self.ask(json!({ "do": "type", "text": text })).await? == true {
            return Ok(());
        }
        // There are no keys for some of it.
        let screen = self.look().await?;
        let before = screen.focused().map(|field| field.text.clone());
        self.set_text(&(before.unwrap_or_default() + text)).await
    }

    async fn set_text(&self, text: &str) -> Result<()> {
        self.touched();
        if self.ask(json!({ "do": "fill", "text": text })).await? == true {
            return Ok(());
        }
        // Fields that apps draw themselves often only know keys.
        self.press("Control+a").await?;
        self.press("Backspace").await?;
        if text.is_empty() || self.ask(json!({ "do": "type", "text": text })).await? == true {
            return Ok(());
        }
        Err(PluginError::invalid(format!("this field does not take {text:?}")))
    }

    async fn press(&self, key: &str) -> Result<()> {
        let (code, meta) = keys::parse(key)?;
        if key.starts_with('#') {
            return self.key(code, meta).await;
        }
        if code != BACK {
            self.ready_for_keys().await?;
        } else if self.is_typing().await? && self.keyboard_is(true, KEYBOARD_COMES_WITHIN).await? {
            // The first one only puts the keyboard away.
            self.key(BACK, 0).await?;
            self.keyboard_is(false, KEYBOARD_GOES_WITHIN).await?;
        }
        self.key(code, meta).await
    }

    fn idle(&self) -> Duration {
        self.touched.lock().unwrap_or_else(PoisonError::into_inner).map_or(Duration::MAX, |touched| touched.elapsed())
    }

    async fn picture(&self) -> Result<Vec<u8>> {
        let picture = self.ask(json!({ "do": "picture" })).await?;
        STANDARD.decode(picture.as_str().unwrap_or_default()).map_err(PluginError::internal)
    }

    async fn film(&self, shot: Shot) -> Result<()> {
        self.end_film(None).await?;
        // One whose test was killed may still be there, or have gone with its connection.
        let notes = format!("remember film '[ ! -e {FILM}.pid ] || kill -INT $(cat {FILM}.pid) || ! kill -0 $(cat {FILM}.pid)'");
        settings::change(&self.adb, &notes, &format!("rm -f {FILM} {FILM}.pid")).await?;
        let size = self.adb.shell("wm size").await?;
        let (width, height) = film_size(&size, shot).ok_or_else(|| PluginError::internal(format!("no size in {size:?}")))?;
        // Older ones stop after three minutes, whatever they are told.
        let command = format!(
            "echo $$ > {FILM}.pid; screenrecord --help 2>&1 | grep -q 'Set to 0' && limit='--time-limit 0'; \
             exec screenrecord $limit --size {width}x{height} {FILM}"
        );
        let adb = self.adb.clone();
        let filming = tokio::spawn(async move { adb.run(&command).await });
        // It can be stopped once there is a file.
        let begun = format!("for i in $(seq 200); do [ -e {FILM} ] && exit 0; sleep 0.05; done; exit 1");
        if self.adb.run(&begun).await?.code != 0 || filming.is_finished() {
            let said = if filming.is_finished() {
                filming.await.map_err(PluginError::internal)?.map(|said| said.stderr)
            } else {
                Ok(String::new())
            };
            return Err(PluginError::internal(format!("the device cannot film its screen: {}", said?.trim())));
        }
        *self.film.lock().await = Some((Instant::now(), filming));
        Ok(())
    }

    async fn end_film(&self, to: Option<&Path>) -> Result<()> {
        let Some((begun, filming)) = self.film.lock().await.take() else { return Ok(()) };
        if to.is_some() {
            sleep(SHORTEST_FILM.saturating_sub(begun.elapsed())).await;
        }
        self.adb.run(&format!("kill -INT $(cat {FILM}.pid)")).await?;
        let ended = timeout(FILM_ENDS_WITHIN, filming).await;
        ended.map_err(|_| PluginError::timeout("the device did not stop filming"))?.map_err(PluginError::internal)??;
        if let Some(to) = to {
            let video = self.adb.pull(FILM).await?;
            tokio::fs::write(to, video).await.map_err(PluginError::internal)?;
        }
        self.adb.run(&format!("rm -f {FILM} {FILM}.pid")).await.map(drop)
    }
}

/// The size of a video of a screen that `wm size` tells about.
fn film_size(told: &str, shot: Shot) -> Option<(u64, u64)> {
    // The last line is the one that counts, if someone changed it.
    let (width, height) = told.lines().last()?.rsplit_once(' ')?.1.split_once('x')?;
    let (width, height): (f64, f64) = (width.trim().parse().ok()?, height.trim().parse().ok()?);
    let scale = (FILM_SIDE / width.max(height)).min(1.0);
    // Encoders work in blocks of 16.
    let whole = |side: f64| (side.round() as u64 & !15).max(16);
    Some((whole(shot.width.unwrap_or(width * scale)), whole(shot.height.unwrap_or(height * scale))))
}

#[cfg(test)]
mod tests {
    use everytest_app_sdk::Point;

    use super::*;

    #[test]
    fn films_in_a_size_that_encoders_take() {
        let said = "Physical size: 1080x2424\n";
        assert_eq!(film_size(said, Shot::default()), Some((560, 1280)));
        assert_eq!(film_size("Physical size: 1080x2424\nOverride size: 540x1200\n", Shot::default()), Some((528, 1200)));
        assert_eq!(film_size(said, Shot { width: Some(320.0), height: Some(640.0) }), Some((320, 640)));
        assert_eq!(film_size("", Shot::default()), None);
    }

    #[test]
    fn knows_what_the_keys_cover() {
        let root = |sides: [i32; 4]| json!({ "package": "app", "class": "EditText", "box": sides, "is": "vet" });
        let screen = screen(&json!({ "changes": 1, "windows": [
            { "keyboard": true, "box": [0, 750, 540, 1137], "root": root([0, 32, 540, 1200]), "lost": 0 },
            { "active": true, "box": [0, 0, 540, 1200], "root": root([0, 40, 540, 95]), "lost": 2, "title": "Search" },
            { "title": "Stuck", "box": [0, 0, 540, 1200], "lost": 0 },
        ] }));
        assert_eq!(screen.covering(0, Point { x: 100.0, y: 60.0 }), None);
        assert_eq!(screen.covering(0, Point { x: 100.0, y: 800.0 }), screen.keyboard);
        assert_eq!(screen.title, "app");
        assert_eq!(screen.silent, ["2 elements of the window \"Search\" do not answer", "the window \"Stuck\" does not answer"]);
    }

    /// A device whose helper gives these answers, one for each question.
    async fn answering(answers: &'static [&'static str]) -> Device {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut asked = BufReader::new(stream);
            for answer in answers {
                asked.read_line(&mut String::new()).await.unwrap();
                asked.get_mut().write_all(format!("{answer}\n").as_bytes()).await.unwrap();
            }
        });
        let device = Device::new("none".to_owned(), None);
        let lines = BufReader::new(TcpStream::connect(address).await.unwrap());
        let shell = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let shell = TcpStream::connect(shell.local_addr().unwrap()).await.unwrap();
        *device.helper.lock().await = Some(Helper { lines, _shell: shell });
        device
    }

    #[tokio::test]
    async fn looks_again_when_android_loses_its_windows() {
        const LOST: &str = r#"{"error":"java.lang.NullPointerException: Attempt to invoke interface method 'int java.util.List.size()' on a null object reference"}"#;
        let device = answering(&[LOST, r#"{"ok":{"changes":7,"windows":[]}}"#]).await;
        assert_eq!(device.look().await.unwrap().changes, 7);
        let device = answering(&[r#"{"error":"java.lang.IllegalStateException: UiAutomation not connected"}"#]).await;
        assert!(device.look().await.is_err());
    }
}
