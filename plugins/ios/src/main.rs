//! Apps on iPhones and iPads, simulated and real.

mod ahead;
mod device;
mod keys;
mod permissions;
mod phone;
mod pool;
mod screen;
mod simctl;

use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};

use everytest_app_sdk::{Driver, actions, answer, film_actions, view};
use everytest_plugin_sdk::{
    Action, ActionKind, ErrorCode, Events, Json, Plugin, PluginError, Result, Setting, Setup, Usage, VIEW, from_json, phases,
    serve, settings, to_json,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    sync::Mutex,
    time::{Instant, sleep},
};

use crate::{
    device::{Answer, Device, Way, is_running},
    pool::{Pool, Wanted},
};

/// How soon the system asks whether an app may open a link.
const ASKS_WITHIN: Duration = Duration::from_secs(2);

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (
        ActionKind::Act,
        "launch",
        "Start the app again; { clear } also deletes what it stored, { url } opens it with a link. \
         { package, permissions, arguments, stop } starts any app there is",
    ),
    (ActionKind::Act, "stop", "End the app, or the one with this identifier"),
    (ActionKind::Act, "clearData", "Delete what the app with this identifier stored"),
    (ActionKind::Act, "clearKeychain", "Empty the keychain"),
    (
        ActionKind::Act,
        "allow",
        "Give an app permissions, or take them: `allow('org.example', { camera: 'allow', location: 'deny' })`",
    ),
    (ActionKind::Act, "openUrl", "Open a link as another app would"),
    (ActionKind::Act, "setOrientation", "`portrait` or `landscape`; also `landscape-left`, `landscape-right` and `upside-down`"),
    (ActionKind::Act, "setColorScheme", "`light` or `dark`"),
    (ActionKind::Act, "setLocation", "Where the device is: { latitude, longitude }"),
    (ActionKind::Act, "addMedia", "Put pictures and videos into the photo library; takes the paths of the files"),
    (ActionKind::Act, "notify", "Deliver a push notification to the app; takes its payload"),
    (ActionKind::Read, "colorScheme", "Which of them it is"),
    (ActionKind::Read, "logs", "What the app logged since the test began"),
];

/// How long `simctl` gets to end an app, which it does in less than a second.
const ENDS_WITHIN: Duration = Duration::from_secs(10);

/// The system takes its time to write about a crash.
const REPORTED_WITHIN: Duration = Duration::from_secs(20);

/// The option `iosOptions`.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    /// A simulator or a real device of the user. Without it, tests have simulators of their own.
    udid: Option<String>,
    /// Like `iPhone 18 Pro`.
    device: Option<String>,
    /// How many simulators may run, for as many tests at once.
    devices: Option<usize>,
    /// An app built for the simulator, a directory that ends in `.app`.
    app: Option<PathBuf>,
    /// An app that is there already. What it stored stays.
    bundle_id: Option<String>,
    /// Whether the app keeps what it stored in the test before.
    keep_data: bool,
    /// Whether the app is asked for its permissions instead of having them.
    ask_permissions: bool,
    /// Whether the test starts the app itself.
    waits: bool,
}

#[derive(Default)]
struct Ios {
    pool: Arc<Pool>,
}

struct Phone {
    device: Arc<Device>,
    pool: Arc<Pool>,
    app: Option<PathBuf>,
    bundle: Option<String>,
    directory: PathBuf,
    grants: bool,
    /// Whether the app goes on when the session has ended.
    stays: AtomicBool,
    began: SystemTime,
    events: Events,
    /// The process of the app, unless it was stopped.
    running: Mutex<Option<u64>>,
    is_closed: Mutex<bool>,
}

impl Plugin for Ios {
    type Session = Phone;

    fn name(&self) -> &str {
        "ios"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            (
                "udid",
                "A simulator of yours, or a real iPhone or iPad by its name or identifier. Without it, tests have simulators of their own",
            ),
            ("device", "Like `iPhone 18 Pro`"),
            ("devices", "How many simulators may run, for as many tests at once"),
            ("app", "An app built for the simulator, or signed for a real device: a folder that ends in `.app`"),
            ("bundleId", "An app that is there already"),
            ("keepData", "Whether the app keeps what it stored in the test before"),
            ("askPermissions", "Whether the app is asked for its permissions instead of having them"),
            ("waits", "Whether the test starts the app itself"),
        ])
    }

    fn actions(&self) -> Vec<Action> {
        let action = |(kind, name, about): &(ActionKind, &str, &str)| Action {
            name: (*name).into(),
            description: (*about).into(),
            kind: *kind,
        };
        actions().into_iter().chain(film_actions()).chain(ACTIONS.iter().map(action)).collect()
    }

    async fn open(&self, config: Option<&serde_json::value::RawValue>, events: Events) -> Result<Phone> {
        let setup: Setup = config.map(|config| from_json(Some(config))).transpose()?.unwrap_or_default();
        let options: Options = setup.options.map(|options| from_json(Some(&options))).transpose()?.unwrap_or_default();
        if !cfg!(target_os = "macos") {
            return Err(PluginError::invalid("iPhones and their simulators need a Mac"));
        }
        let wanted =
            Wanted { udid: options.udid.as_deref(), model: options.device.as_deref(), at_most: options.devices.unwrap_or(1) };
        if let Some(app) = options.app.as_ref().map(|app| setup.directory.join(app)).filter(|app| !app.exists()) {
            return Err(PluginError::invalid(format!("there is no app at {}", app.display())));
        }
        let device = self.pool.take(&wanted).await?;
        let phone = Phone::begin(&device, &self.pool, setup.directory, options, events).await;
        if phone.is_err() {
            self.pool.give_back(&device).await;
        }
        phone
    }

    async fn call(&self, phone: &Phone, action: &str, params: Option<&serde_json::value::RawValue>) -> Result<Json> {
        // Of the start of the fixture too: nobody listens to a session before it is open.
        phone.tell_remark();
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        if action == VIEW {
            let mut seen = view(&*phone.device, "The phone").await?;
            seen.lines.splice(..0, phone.crash().await);
            return to_json(&seen);
        }
        if let Some(answer) = phone.for_other_clients(action, &usage).await? {
            return to_json(&answer);
        }
        if ACTIONS.iter().any(|(_, name, _)| *name == action) {
            let answer = phases::spend(phases::START, phone.answer(action, &usage)).await;
            phone.tell_remark();
            return to_json(&answer?);
        }
        to_json(&answer(&*phone.device, action, &usage, &phone.directory).await?)
    }

    async fn close(&self, phone: &Phone) -> Result<()> {
        let mut is_closed = phone.is_closed.lock().await;
        if !std::mem::replace(&mut *is_closed, true) {
            let _ = phone.device.end_film(None).await;
            if !phone.stays.load(Ordering::Relaxed) {
                phone.stop().await;
            }
            phone.pool.give_back(&phone.device).await;
        }
        Ok(())
    }

    async fn shutdown(&self) {
        self.pool.stop().await;
    }
}

fn only_simulated(what: &str, instead: &str) -> PluginError {
    PluginError::invalid(format!("{what} only works in a simulator; {instead}"))
}

/// Fails for an app that was built for the other kind of device.
async fn fits(app: &Path, device: &Device) -> Result<()> {
    let is_for = device::platform_of(app).await;
    match (&device.phone, is_for.as_deref()) {
        (Some(phone), Some("iPhoneSimulator")) if phone.platform == "iOS" => Err(PluginError::invalid(format!(
            "{} is built for the simulator. Build it for the phone: xcodebuild -destination 'generic/platform=iOS'",
            app.display()
        ))),
        (None, Some("iPhoneOS")) => {
            let how = phone::how_to_name().await.unwrap_or("No real iPhone is connected".into());
            Err(PluginError::invalid(format!("{} is built for a real device, and this is a simulator. {how}", app.display())))
        }
        _ => Ok(()),
    }
}

impl Phone {
    async fn begin(device: &Arc<Device>, pool: &Arc<Pool>, directory: PathBuf, options: Options, events: Events) -> Result<Self> {
        let mut phone = Self {
            device: Arc::clone(device),
            pool: Arc::clone(pool),
            app: options.app.map(|app| directory.join(app)),
            bundle: options.bundle_id,
            directory,
            grants: !options.ask_permissions,
            stays: AtomicBool::default(),
            began: SystemTime::now(),
            events,
            running: Mutex::default(),
            is_closed: Mutex::default(),
        };
        if let Some(app) = &phone.app {
            fits(app, device).await?;
            device.signed_like(app).await;
        }
        device.agrees.store(device.phone.is_some() && phone.grants, Ordering::Relaxed);
        // What the test before left unanswered would be in the way of this one.
        device.answer_prompt(Answer::No).await?;
        if let Some(app) = &phone.app {
            phone.bundle = Some(device.install(app, !options.keep_data, phone.grants).await?);
        }
        if phone.bundle.is_some() && !options.waits {
            phone.launch().await?;
        }
        Ok(phone)
    }

    /// Puts what the test should know about the last start of the app into its trace.
    fn tell_remark(&self) {
        if let Some(text) = self.device.take_remark()
            && let Ok(note) = to_json(&json!({ "text": text }))
        {
            self.events.emit("note", note);
        }
    }

    fn bundle(&self) -> Result<&str> {
        self.bundle.as_deref().ok_or_else(|| PluginError::invalid("iosOptions needs an `app` or a `bundleId` for this"))
    }

    async fn stop(&self) {
        let pid = self.running.lock().await.take();
        if let Some(phone) = &self.device.phone {
            if let Some(pid) = pid {
                let _ = phone.terminate(pid).await;
            }
            return;
        }
        if let Some(bundle) = &self.bundle {
            // Which fails if it does not run, and hangs at times.
            let ended = simctl::run_within(ENDS_WITHIN, &["terminate", &self.device.udid, bundle]).await;
            if ended.is_err_and(|error| error.code == ErrorCode::Timeout)
                && let Some(pid) = pid
            {
                simctl::kill(&self.device.udid, pid);
            }
        }
    }

    async fn launch(&self) -> Result<()> {
        let mut running = self.running.lock().await;
        *running = None;
        *running = Some(self.device.launch(self.bundle()?, true, &[]).await?);
        Ok(())
    }

    async fn launch_other(&self, wanted: &Value) -> Result<()> {
        let bundle = wanted["package"].as_str().unwrap_or_default();
        if wanted["clear"] == true {
            self.device.clear(bundle).await?;
        }
        self.allow(bundle, &wanted["permissions"]).await?;
        let arguments = wanted["arguments"].as_object().into_iter().flatten().flat_map(|(name, value)| {
            let is_named = value.is_boolean() || name.starts_with('-');
            let value = value.as_str().map_or_else(|| value.to_string(), ToOwned::to_owned);
            [if is_named { name.clone() } else { format!("-{name}") }, value]
        });
        let mut running = self.running.lock().await;
        *running = None;
        *running = Some(self.device.launch(bundle, wanted["stop"] != false, &arguments.collect::<Vec<_>>()).await?);
        Ok(())
    }

    /// Gives an app permissions, or takes them away: `{ all: 'allow', camera: 'deny' }`.
    async fn allow(&self, bundle: &str, wanted: &Value) -> Result<()> {
        if self.device.phone.is_some() {
            if wanted.as_object().is_some_and(|wanted| !wanted.is_empty()) {
                return Err(only_simulated("Set a permission", "use `askPermissions` and tap the answer in the test"));
            }
            return Ok(());
        }
        self.device.allow(bundle, wanted).await
    }

    /// Why the app is gone, if it crashed.
    async fn crash(&self) -> Vec<String> {
        let Some(pid) = *self.running.lock().await else { return Vec::new() };
        if self.device.phone.is_some() {
            return if self.device.runs(pid).await { Vec::new() } else { vec!["The app ended by itself.".into()] };
        }
        if is_running(pid).await {
            return Vec::new();
        }
        let end = Instant::now() + REPORTED_WITHIN;
        loop {
            if let Some(report) = self.report(pid) {
                return told(&report);
            }
            if Instant::now() >= end {
                return vec!["The app ended by itself, and there is no crash report.".into()];
            }
            sleep(Duration::from_millis(100)).await;
        }
    }

    /// What the system wrote about the end of a process.
    fn report(&self, pid: u64) -> Option<Value> {
        let home = env::var_os("HOME").map(PathBuf::from)?;
        let files = fs::read_dir(home.join("Library/Logs/DiagnosticReports")).ok()?.flatten();
        let is_new = |file: &fs::DirEntry| {
            let written = file.metadata().and_then(|about| about.modified());
            file.path().extension().is_some_and(|extension| extension == "ips") && written.is_ok_and(|at| at >= self.began)
        };
        files.filter(is_new).find_map(|file| {
            let report = fs::read_to_string(file.path()).ok()?;
            // A line about the report, and then the report.
            let body: Value = serde_json::from_str(report.split_once('\n')?.1).ok()?;
            (body["pid"] == pid).then_some(body)
        })
    }

    /// What only `everytest appium` asks for, whose clients have their own idea of a screen.
    async fn for_other_clients(&self, action: &str, usage: &Usage) -> Result<Option<Value>> {
        let first = usage.args.first().unwrap_or(&Value::Null);
        let udid = &*self.device.udid;
        Ok(Some(match action {
            "ask" => self.device.ask(first.clone()).await?,
            "about" => {
                let version = simctl::run(&["getenv", udid, "SIMULATOR_RUNTIME_VERSION"]).await?;
                json!({
                    "udid": udid,
                    "model": self.device.model,
                    "version": String::from_utf8_lossy(&version).trim(),
                    "bundle": self.bundle,
                })
            }
            "letStay" => {
                self.stays.store(true, Ordering::Relaxed);
                Value::Null
            }
            "isRunning" => {
                let bundle = first.as_str().ok_or_else(|| PluginError::invalid("expected the identifier of an app"))?;
                let said = simctl::run(&["spawn", udid, "launchctl", "list"]).await?;
                String::from_utf8_lossy(&said).contains(&format!("UIKitApplication:{bundle}[")).into()
            }
            _ => return Ok(None),
        }))
    }

    async fn answer(&self, action: &str, usage: &Usage) -> Result<Value> {
        let first = usage.args.first().unwrap_or(&Value::Null);
        let text = || first.as_str().ok_or_else(|| PluginError::invalid("expected a text"));
        let either = |yes: &str, no: &str| match text()? {
            given if given == yes => Ok(true),
            given if given == no => Ok(false),
            other => Err(PluginError::invalid(format!("expected {yes} or {no}, not {other}"))),
        };
        let udid = &*self.device.udid;
        let is_real = self.device.phone.is_some();
        match action {
            "stop" if is_real && first.is_string() && first.as_str() != self.bundle.as_deref() => {
                return Err(only_simulated("Stopping another app", "stop() ends the app of the test"));
            }
            "clearKeychain" => {
                if is_real {
                    return Err(only_simulated("Emptying the keychain", "it is that of the owner"));
                }
                simctl::run(&["keychain", udid, "reset"]).await?;
            }
            "setColorScheme" if is_real => {
                let scheme = if either("dark", "light")? { "dark" } else { "light" };
                self.device.ask(json!({ "do": "appear", "as": scheme })).await?;
            }
            "colorScheme" if is_real => return self.device.ask(json!({ "do": "appearance" })).await,
            "addMedia" if is_real => return Err(only_simulated("Adding pictures", "the photos there are the owner's")),
            "notify" if is_real => return Err(only_simulated("Pushing a notification", "send it through Apple's servers")),
            "logs" if is_real => return Err(only_simulated("Reading the log", "the Console app of the Mac shows it")),
            "launch" if first["package"].is_string() => self.launch_other(first).await?,
            "launch" => {
                if first["clear"] == true {
                    let app = self.app.as_ref().ok_or_else(|| PluginError::invalid("only an `app` can be cleared"))?;
                    self.device.install(app, true, self.grants).await?;
                }
                self.launch().await?;
                if let Some(url) = first["url"].as_str() {
                    self.open(url, Duration::from_millis(usage.timeout)).await?;
                }
            }
            // Which fails if it does not run.
            "stop" if !is_real && first.is_string() => drop(simctl::run(&["terminate", udid, text()?]).await),
            "stop" => self.stop().await,
            "clearData" => self.device.clear(text()?).await?,
            "allow" => self.allow(text()?, usage.args.get(1).unwrap_or(&Value::Null)).await?,
            // Whether to open it is up to the test then.
            "openUrl" if !is_real && usage.args.get(1).is_some_and(|given| given["asks"] == true) => {
                simctl::run(&["openurl", udid, text()?]).await?;
            }
            "openUrl" => self.open(text()?, Duration::from_millis(usage.timeout)).await?,
            "setOrientation" => {
                // As `UIDeviceOrientation` counts them.
                let orientation = match text()? {
                    "portrait" => 1,
                    "upside-down" => 2,
                    "landscape" | "landscape-left" => 3,
                    "landscape-right" => 4,
                    other => return Err(PluginError::invalid(format!("expected portrait or landscape, not {other}"))),
                };
                self.device.ask(json!({ "do": "turn", "orientation": orientation })).await?;
            }
            "setColorScheme" => {
                let scheme = if either("dark", "light")? { "dark" } else { "light" };
                simctl::run(&["ui", udid, "appearance", scheme]).await?;
            }
            "setLocation" => {
                let (Some(latitude), Some(longitude)) = (first["latitude"].as_f64(), first["longitude"].as_f64()) else {
                    return Err(PluginError::invalid("expected { latitude, longitude }"));
                };
                if is_real {
                    self.device.ask(json!({ "do": "move", "latitude": latitude, "longitude": longitude })).await?;
                } else {
                    simctl::run(&["location", udid, "set", &format!("{latitude},{longitude}")]).await?;
                }
            }
            "addMedia" => {
                let files = first.as_array().into_iter().flatten().filter_map(Value::as_str);
                let files: Vec<_> = files.map(|file| self.directory.join(file).to_string_lossy().into_owned()).collect();
                let arguments: Vec<_> = ["addmedia", udid].into_iter().chain(files.iter().map(String::as_str)).collect();
                simctl::run(&arguments).await?;
            }
            "notify" => {
                let payload = if first.is_string() { json!({ "aps": { "alert": first } }) } else { first.clone() };
                simctl::run_with(&["push", udid, self.bundle()?, "-"], payload.to_string().as_bytes()).await?;
            }
            "colorScheme" => {
                let said = simctl::run(&["ui", udid, "appearance"]).await?;
                return Ok(String::from_utf8_lossy(&said).trim().into());
            }
            "logs" => return Ok(self.logs().await?.into()),
            other => return Err(PluginError::unsupported(other)),
        }
        Ok(Value::Null)
    }

    async fn open_on_phone(&self, url: &str) -> Result<()> {
        self.device.ask(json!({ "do": "open", "url": url })).await?;
        // The system asks whether the app may open it, unless the browser does.
        let end = Instant::now() + ASKS_WITHIN;
        while !url.starts_with("http") && !self.device.answer_prompt(Answer::Yes).await? && Instant::now() < end {
            sleep(Duration::from_millis(20)).await;
        }
        Ok(())
    }

    /// Opens a link, and waits until an app has it.
    async fn open(&self, url: &str, limit: Duration) -> Result<()> {
        if self.device.phone.is_some() {
            return self.open_on_phone(url).await;
        }
        let end = Instant::now() + limit;
        if let Some(bundle) = &self.bundle {
            self.device.approve(url, bundle).await;
        }
        let mut link = self.device.follow(url, limit).await?;
        simctl::run(&["openurl", &self.device.udid, url]).await?;
        let mut was_asked = false;
        loop {
            // The system asks whether the app may open it if it does not know yet, and late when it is busy.
            was_asked |= self.device.answer_prompt(Answer::Yes).await?;
            link.follow().await?;
            if link.way == Way::Arrived {
                self.device.follow_pages(link);
                return Ok(());
            }
            if Instant::now() >= end {
                let what = match link.way {
                    Way::Given(bundle) => format!("the system gave it to {bundle}, which did not take it"),
                    _ if was_asked => "the system asked whether to open it, and did not do so after the answer".to_owned(),
                    _ => "the system did not open it".to_owned(),
                };
                return Err(PluginError::timeout(format!("{url} did not arrive: {what}")));
            }
        }
    }

    async fn logs(&self) -> Result<String> {
        let bundle = self.bundle()?;
        let running = simctl::run(&["spawn", &self.device.udid, "launchctl", "list"]).await?;
        let running = String::from_utf8_lossy(&running).into_owned();
        let label = format!("UIKitApplication:{bundle}[");
        let pid = running.lines().find(|line| line.contains(&label)).and_then(|line| line.split_whitespace().next());
        let pid = pid.ok_or_else(|| PluginError::invalid(format!("{bundle} does not run")))?;
        let since = self.began.elapsed().unwrap_or(Duration::ZERO).as_secs() + 1;
        let (since, of_it) = (format!("{since}s"), format!("processIdentifier == {pid}"));
        let said = ["spawn", &self.device.udid, "log", "show", "--style", "compact", "--last", &since, "--predicate", &of_it];
        Ok(String::from_utf8_lossy(&simctl::run(&said).await?).into_owned())
    }
}

/// The reason and the place of a crash.
fn told(report: &Value) -> Vec<String> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mut lines =
        vec![format!("The app crashed: {} {}", text(&report["exception"]["type"]), text(&report["exception"]["signal"]))];
    for said in report["asi"].as_object().into_iter().flat_map(|said| said.values()).filter_map(Value::as_array).flatten() {
        lines.extend(text(said).lines().take(5).map(|line| format!("  {line}")));
    }
    let thread = report["faultingThread"].as_u64().and_then(|index| usize::try_from(index).ok()).unwrap_or_default();
    // An exception was thrown elsewhere than where the process ended.
    let thrown = report["lastExceptionBacktrace"].as_array();
    let frames = thrown.or_else(|| report["threads"][thread]["frames"].as_array());
    let named =
        frames.into_iter().flatten().filter(|frame| frame["symbol"].as_str().is_some_and(|name| !name.starts_with('<'))).take(12);
    lines.extend(named.map(|frame| match (frame["sourceFile"].as_str(), frame["sourceLine"].as_u64()) {
        (Some(file), Some(line)) => format!("  at {} ({file}:{line})", text(&frame["symbol"])),
        _ => format!("  at {}", text(&frame["symbol"])),
    }));
    lines
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    serve(Ios::default()).await
}
