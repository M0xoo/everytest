//! What is on the screen of a simulator or a phone and how to touch it, through a helper that runs there.

use std::{
    collections::{HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use everytest_app_sdk::{Area, Driver, Element, Finger, Lock, Point, Screen};
use everytest_plugin_sdk::{ErrorCode, PluginError, Result, Shot};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStderr, ChildStdout, Command},
    sync::Mutex,
    time::{Instant, sleep, timeout, timeout_at},
};

use crate::{
    ahead, keys, permissions,
    phone::{self, Phone, Run},
    screen, simctl,
};

/// Built from `device/` by `device/build.sh`.
const HELPER: &[u8] = include_bytes!("../device/helper");

/// What would change the text that a test types, or make it wait.
const SETTINGS: &[(&str, &str, bool)] = &[
    ("com.apple.keyboard.preferences", "KeyboardAutocorrection", false),
    ("com.apple.keyboard.preferences", "KeyboardAutocapitalization", false),
    ("com.apple.keyboard.preferences", "KeyboardPrediction", false),
    ("com.apple.keyboard.preferences", "KeyboardCheckSpelling", false),
    ("com.apple.keyboard.preferences", "SmartQuotesEnabled", false),
    ("com.apple.keyboard.preferences", "SmartDashesEnabled", false),
    ("com.apple.keyboard.preferences", "KeyboardPeriodShortcut", false),
    ("com.apple.keyboard.preferences", "DidShowContinuousPathIntroduction", true),
    ("com.apple.Accessibility", "ReduceMotionEnabled", true),
];

/// A swipe or a long text takes a while.
const ANSWERS_WITHIN: Duration = Duration::from_secs(60);
/// So that nobody agrees to what they did not read.
const PROMPT_IS_DEAF_FOR: Duration = Duration::from_millis(800);
/// What the log calls a link that the system hands to an app.
const TAKES_A_LINK: &str = "UIOpenURLAction";
/// What the app says when it has it. The system says before that it is sending it, long before if the app has to start.
const RECEIVED: &str = "Received action(s)";
/// In the first second of an app a switch feels a quicker finger, and does not turn. On a slow Mac 150 ms were too quick.
const TURNS_A_SWITCH: Duration = Duration::from_millis(300);
/// How long a field may take to show what was typed.
const SHOWS_WITHIN: Duration = Duration::from_millis(300);
const BOOTS_WITHIN: Duration = Duration::from_secs(200);
const STARTS_WITHIN: Duration = Duration::from_secs(20);
const LEAVES_WITHIN: Duration = Duration::from_secs(20);
const FILMS_WITHIN: Duration = Duration::from_secs(30);

pub struct Device {
    pub udid: String,
    pub model: String,
    pub is_ours: bool,
    /// What it is unless it is a simulator.
    pub phone: Option<Phone>,
    /// Whether the apps there have all permissions. On a phone that takes someone who agrees.
    pub agrees: AtomicBool,
    /// How often it was given back.
    pub uses: AtomicU64,
    /// Whether it is shut down in the end.
    ends: bool,
    helper: Mutex<Option<Helper>>,
    team: Mutex<Option<String>>,
    installed: Mutex<HashMap<PathBuf, App>>,
    /// Since when the system asks something.
    asked_since: Mutex<Option<Instant>>,
    /// Which apps may open which links, as far as the system was told.
    approved: Mutex<HashSet<(String, String)>>,
    film: Mutex<Option<Film>>,
    /// When something was last done to it.
    touched: std::sync::Mutex<Option<Instant>>,
    /// What the test should know about its last start.
    remark: std::sync::Mutex<Option<String>>,
    /// Where the switches were when it was last looked at.
    switches: std::sync::Mutex<Vec<Area>>,
    _lock: Option<Lock>,
}

/// What films the screen right now.
struct Film {
    process: Child,
    /// It would fail to say how it goes if nobody listened.
    said: Lines<BufReader<ChildStderr>>,
    path: PathBuf,
}

/// How far a link came.
#[derive(Debug, Default, PartialEq)]
pub enum Way {
    #[default]
    Unknown,
    /// The system opens it with this app.
    Given(String),
    Arrived,
}

impl Way {
    /// Goes on with a line that the system logged.
    fn follow(&mut self, line: &str, url: &str) {
        let Ok(line) = serde_json::from_str::<Value>(line) else { return };
        let said = line["eventMessage"].as_str().unwrap_or_default();
        if let Some(app) = said.strip_prefix(&format!("Opening URL ({url}) with ")) {
            *self = Self::Given(app.to_owned());
        } else if said.contains(RECEIVED) && said.contains(TAKES_A_LINK) && matches!(self, Self::Given(_)) {
            *self = Self::Arrived;
        }
    }
}

/// Listens to what the system logs about a link.
pub struct Link<'a> {
    url: &'a str,
    pub way: Way,
    _process: Child,
    said: Lines<BufReader<ChildStdout>>,
}

impl Link<'_> {
    /// Listens for a moment, or until it arrived.
    pub async fn follow(&mut self) -> Result<()> {
        let end = Instant::now() + Duration::from_millis(100);
        while self.way != Way::Arrived {
            let Ok(line) = timeout_at(end, self.said.next_line()).await else { break };
            let line = line.map_err(PluginError::internal)?;
            let line = line.ok_or_else(|| PluginError::internal("the log of the simulator ended"))?;
            self.way.follow(&line, self.url);
        }
        Ok(())
    }
}

/// How a question of the system is answered.
#[derive(Clone, Copy)]
pub enum Answer {
    Yes,
    No,
}

struct App {
    bundle: String,
    built: SystemTime,
    grants: bool,
    /// Whether it did not run since it was installed.
    is_untouched: bool,
}

struct Helper {
    process: Child,
    requests: Box<dyn AsyncWrite + Send + Unpin>,
    answers: BufReader<Box<dyn AsyncRead + Send + Unpin>>,
}

impl Helper {
    async fn start(udid: &str) -> Result<Self> {
        let path = directory()?.join("helper");
        if !path.exists() {
            write_program(&path).map_err(PluginError::internal)?;
        }
        let platform = simctl::xcode().await?.join("Platforms/iPhoneSimulator.platform/Developer");
        let (frameworks, private) = (platform.join("Library/Frameworks"), platform.join("Library/PrivateFrameworks"));
        let automation = frameworks.join("XCUIAutomation.framework/XCUIAutomation");
        let mut command = simctl::command(&["spawn", udid]).await?;
        command.arg(&path).arg(automation).stdin(Stdio::piped());
        command.env("SIMCTL_CHILD_DYLD_FRAMEWORK_PATH", format!("{}:{}", frameworks.display(), private.display()));
        command.env("SIMCTL_CHILD_DYLD_LIBRARY_PATH", platform.join("usr/lib"));
        command.stderr(Stdio::null());
        let mut process = command.spawn().map_err(PluginError::internal)?;
        let (Some(requests), Some(answers)) = (process.stdin.take(), process.stdout.take()) else {
            return Err(PluginError::internal("the helper has no pipes"));
        };
        Self::ready(process, Box::new(requests), Box::new(answers)).await
    }

    async fn on_phone(phone: &Phone, team: Option<&str>) -> Result<Self> {
        let Run { process, connection } = phone.start_helper(team).await?;
        let (answers, requests) = connection.into_split();
        Self::ready(process, Box::new(requests), Box::new(answers)).await
    }

    async fn ready(
        process: Child,
        requests: Box<dyn AsyncWrite + Send + Unpin>,
        answers: Box<dyn AsyncRead + Send + Unpin>,
    ) -> Result<Self> {
        let mut helper = Self { process, requests, answers: BufReader::new(answers) };
        let said = helper.answer().await.map_err(|error| PluginError::internal(format!("the helper did not start: {error}")))?;
        match said["error"].as_str() {
            Some(error) => Err(PluginError::internal(format!("the helper did not start: {error}"))),
            None => Ok(helper),
        }
    }

    async fn ask(&mut self, message: &Value) -> std::io::Result<Value> {
        self.requests.write_all(format!("{message}\n").as_bytes()).await?;
        self.answer().await
    }

    async fn answer(&mut self) -> std::io::Result<Value> {
        let mut line = String::new();
        if self.answers.read_line(&mut line).await? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(serde_json::from_str(&line)?)
    }
}

/// Where this process keeps its files.
pub fn directory() -> Result<PathBuf> {
    let directory = env::temp_dir().join(format!("everytest-ios-{}", std::process::id()));
    fs::create_dir_all(&directory).map_err(PluginError::internal)?;
    Ok(directory)
}

/// The path without the points on the way from one to the next. The system adds those itself, and loses some that come
/// faster than the screen is drawn.
fn corners(path: &[(Point, Duration)]) -> impl Iterator<Item = &(Point, Duration)> {
    let is_on_the_way = |index: usize| {
        let [(before, start), (point, at), (after, end)] = &path[index - 1..=index + 1] else { return false };
        let part = (*at - *start).as_secs_f64() / (*end - *start).as_secs_f64();
        let is_there = |from: f64, to: f64, is: f64| (from + (to - from) * part - is).abs() < 0.5;
        is_there(before.x, after.x, point.x) && is_there(before.y, after.y, point.y)
    };
    let last = path.len().saturating_sub(1);
    path.iter()
        .enumerate()
        .filter(move |(index, _)| *index == 0 || *index == last || !is_on_the_way(*index))
        .map(|(_, step)| step)
}

/// Deletes them.
pub fn forget() {
    if let Ok(directory) = directory() {
        let _ = fs::remove_dir_all(directory);
    }
}

fn write_program(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let draft = path.with_extension("draft");
    fs::write(&draft, HELPER)?;
    fs::set_permissions(&draft, fs::Permissions::from_mode(0o755))?;
    fs::rename(draft, path)
}

/// When something in there was changed last.
fn newest(path: &Path) -> std::io::Result<SystemTime> {
    let about = fs::symlink_metadata(path)?;
    let mut newest = about.modified()?;
    if about.is_dir() {
        for entry in fs::read_dir(path)? {
            newest = newest.max(self::newest(&entry?.path())?);
        }
    }
    Ok(newest)
}

impl Device {
    fn new(udid: String, model: String, phone: Option<Phone>, lock: Option<Lock>, ends: bool) -> Self {
        Self {
            udid,
            model,
            is_ours: lock.is_some(),
            phone,
            agrees: AtomicBool::default(),
            uses: AtomicU64::default(),
            ends,
            helper: Mutex::default(),
            team: Mutex::default(),
            installed: Mutex::default(),
            asked_since: Mutex::default(),
            approved: Mutex::default(),
            film: Mutex::default(),
            touched: std::sync::Mutex::default(),
            remark: std::sync::Mutex::default(),
            switches: std::sync::Mutex::default(),
            _lock: lock,
        }
    }

    /// The user's own phone.
    pub fn real(phone: Phone) -> Self {
        Self::new(phone.udid.clone(), String::new(), Some(phone), None, false)
    }

    /// Whether that is its identifier or its name.
    pub fn is_called(&self, name: &str) -> bool {
        self.udid == name || self.phone.as_ref().is_some_and(|phone| phone.names.iter().any(|known| known == name))
    }

    /// Whoever signed the app signs the helper too.
    pub async fn signed_like(&self, app: &Path) {
        if self.phone.is_some() {
            *self.team.lock().await = phone::team_of(app).await;
        }
    }

    /// Starts it if it does not run yet, and answers once it is ready. One with a lock is only there for tests.
    pub async fn start(udid: String, model: String, lock: Option<Lock>, ends: bool) -> Result<Self> {
        let is_ours = lock.is_some();
        let boot = ["bootstatus", &udid, "-b"];
        match simctl::run_within(BOOTS_WITHIN, &boot).await {
            // One that hangs gets a second try. Nobody's own is shut down for that.
            Err(PluginError { code: ErrorCode::Timeout, .. }) if is_ours => {
                let _ = simctl::run(&["shutdown", &udid]).await;
                simctl::run_within(BOOTS_WITHIN, &boot).await?;
            }
            booted => drop(booted?),
        }
        let device = Self::new(udid, model, None, lock, ends);
        if is_ours && let Err(error) = device.ask(json!({ "do": "prefer", "settings": SETTINGS })).await {
            device.stop().await;
            return Err(error);
        }
        Ok(device)
    }

    pub async fn stop(&self) {
        if let Some(mut helper) = self.helper.lock().await.take() {
            if self.phone.is_some() {
                // Once nobody listens any more, it puts back what it changed, and ends.
                drop((helper.requests, helper.answers));
                let _ = timeout(LEAVES_WITHIN, helper.process.wait()).await;
            }
            let _ = helper.process.kill().await;
        }
        if let Some(phone) = &self.phone {
            self.installed.lock().await.clear();
            phone.leave().await;
        }
        if self.ends {
            let _ = simctl::run(&["shutdown", &self.udid]).await;
        }
    }

    /// Asks the helper, which is started when there is none.
    pub async fn ask(&self, message: Value) -> Result<Value> {
        let mut helper = self.helper.lock().await;
        let mut running = match helper.take() {
            Some(running) => running,
            None => match &self.phone {
                Some(phone) => Helper::on_phone(phone, self.team.lock().await.as_deref()).await?,
                None => Helper::start(&self.udid).await?,
            },
        };
        // One that was given up on in the middle of an answer is not put back.
        let answer = timeout(ANSWERS_WITHIN, running.ask(&message)).await;
        let answer = answer.map_err(|_| PluginError::internal("the device does not answer any more"))?;
        let mut answer = answer.map_err(|error| PluginError::closed(format!("the helper on the device is gone: {error}")))?;
        *helper = Some(running);
        match answer["error"].as_str() {
            Some(error) => Err(PluginError::internal(error)),
            None => Ok(answer["ok"].take()),
        }
    }

    async fn see(&self) -> Result<Value> {
        let mut seen = self.ask(json!({ "do": "look" })).await?;
        while self.agrees.load(Ordering::Relaxed) {
            // No is the first of two and the last of three.
            let yes = |seen: &Value| {
                let buttons = screen::buttons_of_alert(&seen["root"]);
                buttons.get(1).or(buttons.first()).copied()
            };
            let Some(first) = yes(&seen) else { break };
            sleep(PROMPT_IS_DEAF_FOR).await;
            seen = self.ask(json!({ "do": "look" })).await?;
            // One that was answered may just have been on its way out.
            if yes(&seen) != Some(first) {
                continue;
            }
            self.ask(json!({ "do": "touch", "path": [[first.x, first.y, 0]], "held": 0 })).await?;
            seen = self.ask(json!({ "do": "look" })).await?;
        }
        let mut since = self.asked_since.lock().await;
        *since = if screen::buttons_of_alert(&seen["root"]).is_empty() { None } else { since.or_else(|| Some(Instant::now())) };
        Ok(seen)
    }

    /// Installs the app at `path`, without anything it stored if `clean`, and answers its bundle identifier.
    pub async fn install(&self, path: &Path, clean: bool, grants: bool) -> Result<String> {
        let built =
            newest(path).map_err(|error| PluginError::invalid(format!("cannot read the app {}: {error}", path.display())))?;
        let mut installed = self.installed.lock().await;
        let known = installed.get(path).filter(|app| app.built == built);
        if let Some(app) = known.filter(|app| app.is_untouched && app.grants == grants || !clean) {
            return Ok(app.bundle.clone());
        }
        let bundle = match known {
            Some(app) => app.bundle.clone(),
            None => bundle_of(path).await?,
        };
        if let Some(phone) = &self.phone {
            let is_first = !installed.values().any(|app| app.bundle == bundle);
            if clean && !is_first {
                phone.uninstall(&bundle).await?;
            }
            phone.install(path, &bundle, is_first).await?;
            if clean {
                // The system may not have forgotten yet what an earlier installation was given.
                self.ask(json!({ "do": "forget", "app": bundle })).await?;
            }
        } else {
            if clean {
                // The only way to be rid of all it stored; what the system keeps for it in memory goes too.
                simctl::run(&["uninstall", &self.udid, &bundle]).await?;
            }
            simctl::run(&["install", &self.udid, &path.to_string_lossy()]).await?;
            if grants {
                permissions::grant_all(&self.udid, &bundle).await?;
            } else if clean {
                permissions::take_all(&self.udid, &bundle).await?;
            }
        }
        installed.insert(path.to_owned(), App { bundle: bundle.clone(), built, grants, is_untouched: true });
        Ok(bundle)
    }

    /// Answers a question of the system with two buttons. Says whether there was one.
    pub async fn answer_prompt(&self, answer: Answer) -> Result<bool> {
        let seen = self.see().await?;
        let buttons = screen::buttons_of_alert(&seen["root"]);
        let button = match answer {
            Answer::Yes => buttons.last(),
            Answer::No => buttons.first(),
        };
        let Some(button) = button else { return Ok(false) };
        self.touch(&Finger::tap(*button)).await?;
        Ok(true)
    }

    /// Lets an app open links like `url` without a question. If that fails, the system asks.
    pub async fn approve(&self, url: &str, bundle: &str) {
        let Some((scheme, _)) = url.split_once(':').filter(|(scheme, _)| !scheme.starts_with("http")) else { return };
        if self.approved.lock().await.insert((scheme.to_owned(), bundle.to_owned())) {
            let who = format!("com.apple.CoreSimulator.CoreSimulatorBridge-->{scheme}");
            let domain = "com.apple.launchservices.schemeapproval";
            let _ = simctl::run(&["spawn", &self.udid, "defaults", "write", domain, &who, bundle]).await;
        }
    }

    /// Listens to what becomes of a link that is opened next, for at most `limit`.
    pub async fn follow<'a>(&self, url: &'a str, limit: Duration) -> Result<Link<'a>> {
        let wanted = format!("eventMessage BEGINSWITH \"Opening URL (\" OR eventMessage CONTAINS \"{TAKES_A_LINK}\"");
        // It ends by itself, too, as nothing else would end it if this process was killed.
        let longest = format!("{}s", limit.as_secs() + 5);
        let stream = ["log", "stream", "--style", "ndjson", "--timeout", &longest, "--predicate", &wanted];
        let mut command = simctl::command(&["spawn", &self.udid]).await?;
        let mut process = command.args(stream).stderr(Stdio::null()).spawn().map_err(PluginError::internal)?;
        let said = process.stdout.take().ok_or_else(|| PluginError::internal("the log of the simulator has no output"))?;
        let mut said = BufReader::new(said).lines();
        // It says what it looks for once it listens.
        let first = timeout(limit, said.next_line()).await;
        let first = first.map_err(|_| PluginError::timeout("the log of the simulator did not open"))?;
        first.map_err(PluginError::internal)?.ok_or_else(|| PluginError::internal("the log of the simulator did not open"))?;
        Ok(Link { url, way: Way::Unknown, _process: process, said })
    }

    /// Deletes all that an app stored, by installing it anew.
    pub async fn clear(&self, bundle: &str) -> Result<()> {
        let path = self.installed.lock().await.iter().find(|(_, app)| app.bundle == bundle).map(|(path, _)| path.clone());
        let path = match path {
            Some(path) => path,
            None if self.phone.is_some() => {
                return Err(PluginError::invalid(format!("{bundle} was on the phone before the tests, which may not empty it")));
            }
            None => {
                let there = simctl::run(&["get_app_container", &self.udid, bundle, "app"]).await?;
                let there = PathBuf::from(String::from_utf8_lossy(&there).trim());
                let copy = directory()?.join(format!("{}-{bundle}", self.udid)).join(there.file_name().unwrap_or_default());
                fs::create_dir_all(copy.parent().unwrap_or(&copy)).map_err(PluginError::internal)?;
                let copied = Command::new("/bin/cp").arg("-Rc").args([&there, &copy]).status().await;
                if !copied.map_err(PluginError::internal)?.success() {
                    return Err(PluginError::internal(format!("cannot copy the app {}", there.display())));
                }
                copy
            }
        };
        self.install(&path, true, false).await.map(drop)
    }

    /// Notes that something was just done to it.
    fn touched(&self) {
        *self.touched.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    pub fn take_remark(&self) -> Option<String> {
        self.remark.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// Starts an app in a simulator, and answers its process.
    async fn start_simulated(&self, bundle: &str, anew: bool, arguments: &[String]) -> Result<u64> {
        let mut command = vec!["launch"];
        command.extend(anew.then_some("--terminate-running-process"));
        command.extend([&*self.udid, bundle]);
        command.extend(arguments.iter().map(String::as_str));
        let began = Instant::now();
        let start = simctl::run(&command);
        // Nothing is changed about somebody's own simulator.
        let (said, before) = if self.is_ours { ahead::make_way(&self.udid, start).await } else { (start.await, Vec::new()) };
        if !before.is_empty() {
            *self.remark.lock().unwrap_or_else(PoisonError::into_inner) = Some(format!(
                "The start of {bundle} took {:.1} s on this busy Mac. iOS was starting {} first, which got no processor time until \
                 EveryTest gave it a higher priority.",
                began.elapsed().as_secs_f64(),
                before.join(", "),
            ));
        }
        let said = String::from_utf8_lossy(&said?).into_owned();
        let pid = said.rsplit(':').next().and_then(|pid| pid.trim().parse::<u64>().ok());
        pid.ok_or_else(|| PluginError::internal(format!("{bundle} did not start: {said}")))
    }

    /// Starts the app, and answers its process once it is in front.
    pub async fn launch(&self, bundle: &str, anew: bool, arguments: &[String]) -> Result<u64> {
        if let Some(app) = self.installed.lock().await.values_mut().find(|app| app.bundle == bundle) {
            app.is_untouched = false;
        }
        self.touched();
        let pid = match &self.phone {
            Some(phone) => phone.launch(bundle, anew, arguments).await?,
            None => self.start_simulated(bundle, anew, arguments).await?,
        };
        let end = Instant::now() + STARTS_WITHIN;
        while Instant::now() < end {
            let seen = self.see().await?;
            // It may begin by asking for a permission.
            if seen["pid"].as_u64() == Some(pid) || !screen::buttons_of_alert(&seen["root"]).is_empty() {
                return Ok(pid);
            }
            sleep(Duration::from_millis(20)).await;
        }
        Err(PluginError::timeout(format!("{bundle} did not come to the front; it may have crashed")))
    }

    /// Whether the field shows `text` behind what was in it, instead of in its place.
    async fn is_added(&self, old: &str, text: &str) -> Result<bool> {
        let end = Instant::now() + SHOWS_WITHIN;
        loop {
            let screen = self.look().await?;
            let now = written(&screen);
            if is_behind(old, text, &now) {
                return Ok(true);
            }
            if now == text {
                return Ok(false);
            }
            if Instant::now() >= end {
                return Ok(text.is_empty() && now == old);
            }
            self.wait(screen.changes, end.saturating_duration_since(Instant::now())).await?;
        }
    }
}

/// What is in the field that has the focus.
fn written(screen: &Screen) -> String {
    focused(screen).map(|element| element.text.clone()).unwrap_or_default()
}

fn focused(screen: &Screen) -> Option<&Element> {
    screen.elements.iter().find(|element| element.is_focused)
}

/// Whether `now` is what typing `text`, or Backspace for none, makes of `old` when nothing is selected.
fn is_behind(old: &str, text: &str, now: &str) -> bool {
    if text.is_empty() {
        return now != text && old.chars().any(|gone| is_put_into(now, &gone.to_string(), old));
    }
    !old.is_empty() && ["", "a"].iter().any(|letter| is_put_into(old, &format!("{letter}{text}"), now))
}

/// Whether `now` is `old` with `what` somewhere in it. Passwords show as dots.
fn is_put_into(old: &str, what: &str, now: &str) -> bool {
    let [old_length, length, new_length] = [old, what, now].map(|text| text.chars().count());
    let is_hidden = now.chars().all(|letter| letter == '•');
    let is_at = |(at, _)| now.starts_with(&old[..at]) && now[at..].starts_with(what) && now.ends_with(&old[at..]);
    new_length == old_length + length && (is_hidden || old.char_indices().chain([(old.len(), ' ')]).any(is_at))
}

/// Something that an app says about itself.
async fn told_by(app: &Path, key: &str) -> Option<String> {
    let mut command = Command::new("/usr/bin/plutil");
    let said = command.args(["-extract", key, "raw", "-o", "-"]).arg(app.join("Info.plist")).output().await.ok()?;
    said.status.success().then(|| String::from_utf8_lossy(&said.stdout).trim().to_owned())
}

/// What an app was built for, such as `iPhoneOS`, if it says so.
pub async fn platform_of(app: &Path) -> Option<String> {
    told_by(app, "CFBundleSupportedPlatforms.0").await
}

async fn bundle_of(app: &Path) -> Result<String> {
    let bundle = told_by(app, "CFBundleIdentifier").await;
    bundle.ok_or_else(|| PluginError::invalid(format!("{} is not an app for iOS; it has no Info.plist", app.display())))
}

impl Driver for Device {
    async fn look(&self) -> Result<Screen> {
        let screen = screen::screen(&self.see().await?);
        let switches = screen.elements.iter().filter(|element| element.role == "switch").map(|element| element.area);
        *self.switches.lock().unwrap_or_else(PoisonError::into_inner) = switches.collect();
        Ok(screen)
    }

    async fn wait(&self, changes: u64, limit: Duration) -> Result<()> {
        self.ask(json!({ "do": "wait", "since": changes, "limit": limit.as_millis() })).await.map(drop)
    }

    async fn touch(&self, finger: &Finger) -> Result<bool> {
        self.touched();
        let asked = *self.asked_since.lock().await;
        if let Some(since) = asked {
            sleep((since + PROMPT_IS_DEAF_FOR).saturating_duration_since(Instant::now())).await;
        }
        let is_on_switch = matches!(finger.path[..], [(point, _)]
            if self.switches.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|switch| switch.has(point)));
        let held = if is_on_switch { finger.held.max(TURNS_A_SWITCH) } else { finger.held };
        let path: Vec<_> = corners(&finger.path).map(|(point, at)| json!([point.x, point.y, at.as_millis()])).collect();
        self.ask(json!({ "do": "touch", "path": path, "held": held.as_millis() })).await.map(|_| true)
    }

    async fn hide_keyboard(&self) -> Result<bool> {
        // There is no key for it.
        Ok(false)
    }

    fn idle(&self) -> Duration {
        self.touched.lock().unwrap_or_else(PoisonError::into_inner).map_or(Duration::MAX, |touched| touched.elapsed())
    }

    async fn type_text(&self, text: &str) -> Result<()> {
        self.touched();
        self.ask(json!({ "do": "type", "text": text })).await.map(drop)
    }

    async fn set_text(&self, text: &str) -> Result<()> {
        for _ in 0..3 {
            let screen = self.look().await?;
            let mut old = written(&screen);
            // A busy app misses Meta and writes the letter.
            if !old.is_empty() || text.is_empty() {
                self.press("Meta+a").await?;
            } else {
                // A field with the words of its placeholder looks like an empty one.
                old = focused(&screen).map(|field| field.placeholder.clone()).unwrap_or_default();
            }
            if text.is_empty() {
                self.press("Backspace").await?
            } else {
                self.type_text(text).await?
            }
            if !self.is_added(&old, text).await? {
                return Ok(());
            }
        }
        Err(PluginError::timeout("the field keeps what was in it"))
    }

    async fn press(&self, key: &str) -> Result<()> {
        let (key, modifiers) = keys::parse(key)?;
        // The keys themselves do nothing on newer versions of iOS, and the characters do.
        if ["\r", "\u{8}"].contains(&key.as_str()) && modifiers == 0 {
            return self.type_text(&key).await;
        }
        self.touched();
        self.ask(json!({ "do": "key", "key": key, "modifiers": modifiers })).await.map(drop)
    }

    async fn picture(&self) -> Result<Vec<u8>> {
        if self.phone.is_some() {
            let picture = self.ask(json!({ "do": "picture" })).await?;
            return STANDARD.decode(picture.as_str().unwrap_or_default()).map_err(PluginError::internal);
        }
        let path = directory()?.join(format!("{}.png", self.udid));
        simctl::run(&["io", &self.udid, "screenshot", "--type=png", &path.to_string_lossy()]).await?;
        let picture = fs::read(&path).map_err(PluginError::internal)?;
        let _ = fs::remove_file(&path);
        Ok(picture)
    }

    // The size is that of the screen, whatever is asked for: `simctl` knows no other.
    async fn film(&self, _: Shot) -> Result<()> {
        self.end_film(None).await?;
        if self.phone.is_some() {
            return self.ask(json!({ "do": "film" })).await.map(drop);
        }
        let path = directory()?.join(format!("{}.mp4", self.udid));
        let arguments = ["io", &self.udid, "recordVideo", "--codec=h264", "--force", &path.to_string_lossy()];
        let mut process = simctl::command(&arguments).await?.stdout(Stdio::null()).spawn().map_err(PluginError::internal)?;
        let stderr = process.stderr.take().ok_or_else(|| PluginError::internal("simctl has no output"))?;
        let mut said = BufReader::new(stderr).lines();
        let mut last = String::new();
        let begin = async {
            while let Some(line) = said.next_line().await.map_err(PluginError::internal)? {
                if line.contains("Recording started") {
                    return Ok(());
                }
                last = line;
            }
            Err(PluginError::internal("it stopped"))
        };
        let begun = timeout(FILMS_WITHIN, begin).await.unwrap_or_else(|_| Err(PluginError::timeout("it did not begin")));
        begun
            .map_err(|error| PluginError::new(error.code, format!("the simulator cannot be filmed: {} {last}", error.message)))?;
        *self.film.lock().await = Some(Film { process, said, path });
        Ok(())
    }

    async fn end_film(&self, to: Option<&Path>) -> Result<()> {
        if self.phone.is_some() {
            let film = self.ask(json!({ "do": "endFilm" })).await?;
            let (Some(film), Some(to)) = (film.as_str(), to) else { return Ok(()) };
            return fs::write(to, STANDARD.decode(film).map_err(PluginError::internal)?).map_err(PluginError::internal);
        }
        let Some(Film { mut process, mut said, path }) = self.film.lock().await.take() else { return Ok(()) };
        if let Some(id) = process.id() {
            // It completes the file when it is interrupted.
            Command::new("/bin/kill").args(["-INT", &id.to_string()]).status().await.map_err(PluginError::internal)?;
        }
        let end = async {
            while let Ok(Some(_)) = said.next_line().await {}
            process.wait().await
        };
        let ended = timeout(FILMS_WITHIN, end).await;
        let written = match (ended, to) {
            (Err(_), _) => Err(PluginError::timeout("the simulator did not stop filming")),
            (Ok(_), Some(to)) => fs::copy(&path, to).map(drop).map_err(PluginError::internal),
            (Ok(_), None) => Ok(()),
        };
        let _ = fs::remove_file(&path);
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sees_when_nothing_was_selected() {
        assert!(is_behind("camera", "cam", "cameracam"));
        assert!(is_behind("•••", "new", "••••••"));
        assert!(is_behind("cam", "", "ca"));
        assert!(is_behind("camera", "cam", "cameraacam"));
        assert!(is_behind("•••", "new", "•••••••"));
        assert!(is_behind("ice cream", "cam", "ice camcream"));
        assert!(is_behind("crème", "", "crèe"));
        assert!(!is_behind("camera", "cam", "cam"));
        assert!(!is_behind("cam", "", ""));
        assert!(!is_behind("", "cam", "cam"));
        assert!(!is_behind("a", "", ""));
        assert!(!is_behind("+1 555", "555", "+1 555"));
    }

    #[test]
    fn sends_only_the_corners_of_a_gesture() {
        let step = |y: f64, at: u64| (Point { x: 5.0, y }, Duration::from_millis(at));
        let path = [step(400.0, 0), step(300.0, 10), step(200.0, 20), step(100.0, 30), step(100.0, 90)];
        assert_eq!(corners(&path).copied().collect::<Vec<_>>(), [path[0], path[3], path[4]]);
    }

    #[test]
    fn follows_a_link_to_the_app() {
        let line = |said: &str| json!({ "eventMessage": said }).to_string();
        let given = line("Opening URL (shopping://list) with org.everytest.shopping");
        let sent = line("[(FBSceneManager):sceneID:org.everytest.shopping-default] Sending action(s) in update: UIOpenURLAction");
        let taken =
            line("[(FBSceneManager):sceneID:org.everytest.shopping-default] Received action(s) in scene-create: UIOpenURLAction");
        let way = |url: &str, log: &[&str]| {
            let mut way = Way::Unknown;
            log.iter().for_each(|line| way.follow(line, url));
            way
        };
        let list = "shopping://list";
        assert_eq!(way(list, &["", "Filtering the log data"]), Way::Unknown);
        assert_eq!(way(list, &[&given]), Way::Given("org.everytest.shopping".to_owned()));
        assert_eq!(way(list, &[&given, &sent]), Way::Given("org.everytest.shopping".to_owned()));
        assert_eq!(way(list, &[&given, &sent, &taken]), Way::Arrived);
        // Those of another link.
        assert_eq!(way(list, &[&taken]), Way::Unknown);
        assert_eq!(way("shopping://other", &[&given, &taken]), Way::Unknown);
    }
}
