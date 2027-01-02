//! Drives apps on Android devices and emulators.

mod adb;
mod device;
mod keys;
mod pool;
mod ports;
mod refusals;
mod settings;

use std::{
    collections::HashSet,
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use adb::Output;
use device::Device;
use everytest_app_sdk::{Driver, Named, actions, answer, film_actions, named, view};
use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting, Setup, Usage, VIEW, from_json, phases, serve,
    settings, to_json,
};
use pool::{Pool, Wanted};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{sync::Mutex, time::timeout};

/// What only Android has.
const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (
        ActionKind::Act,
        "launch",
        "Start the app anew; { clear } to empty it first, { url } to open that in it. \
         { package, permissions, arguments, stop } starts any app there is",
    ),
    (ActionKind::Act, "stop", "Stop the app, or the one with this package"),
    (ActionKind::Act, "clearData", "Empty the app with this package"),
    (
        ActionKind::Act,
        "allow",
        "Give an app permissions, or take them: `allow('org.example', { camera: 'allow', location: 'deny' })`",
    ),
    (ActionKind::Act, "setLocation", "Where the device is; { latitude, longitude }"),
    (ActionKind::Act, "addMedia", "Put pictures and videos into the gallery; takes the paths of the files"),
    (ActionKind::Act, "openUrl", "Open an address, in whatever app is for it"),
    (ActionKind::Act, "shell", "Run a command on the device; answers { stdout, stderr, exitCode }"),
    (ActionKind::Act, "setOrientation", "`portrait` or `landscape`; also `landscape-left`, `landscape-right` and `upside-down`"),
    (ActionKind::Act, "setColorScheme", "`light` or `dark`"),
    (ActionKind::Act, "setOffline", "Take the device off the network, or back on it"),
    (ActionKind::Read, "colorScheme", "Which of them it is"),
    (ActionKind::Read, "isOffline", "Whether it is off the network"),
    (ActionKind::Read, "activity", "The activity in front"),
    (ActionKind::Read, "logs", "What the device logged since the test began"),
];

/// The option `androidOptions`.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    /// A device by its name in `adb devices`, or several. Without it, any emulator, but never a real phone.
    serial: Option<Named>,
    avd: Option<String>,
    /// How many emulators may run, for as many tests at once.
    devices: Option<usize>,
    /// An APK to install.
    app: Option<PathBuf>,
    /// An app that is there already.
    package: Option<String>,
    activity: Option<String>,
    /// Whether the app keeps what it stored in the test before.
    keep_data: bool,
    /// Whether the app is asked for its permissions instead of having them.
    ask_permissions: bool,
    /// Whether the test starts the app itself.
    waits: bool,
    /// Whether the app stays as it is when the test ends.
    leaves_running: bool,
    /// Ports of this computer that are `localhost` on the device too.
    ports: Vec<u16>,
}

#[derive(Default)]
struct Android {
    pool: Arc<Pool>,
}

struct Phone {
    device: Arc<Device>,
    pool: Arc<Pool>,
    directory: PathBuf,
    package: Option<String>,
    activity: Option<String>,
    /// Whether the app has all permissions.
    grants: bool,
    /// The time on the device when the test began.
    since: String,
    leaves_running: bool,
    is_closed: Mutex<bool>,
}

impl Plugin for Android {
    type Session = Phone;

    fn name(&self) -> &str {
        "android"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("serial", "A device by its name in `adb devices`, or a list of them. A real one is only used when it is named"),
            ("avd", "The emulator to start"),
            ("devices", "How many emulators may run, for as many tests at once"),
            ("app", "An APK to install"),
            ("package", "An app that is there already"),
            ("activity", "The activity to start"),
            ("keepData", "Whether the app keeps what it stored in the test before"),
            ("askPermissions", "Whether the app is asked for its permissions instead of having them"),
            ("waits", "Whether the test starts the app itself"),
            ("leavesRunning", "Whether the app stays as it is when the test ends"),
            ("ports", "Ports of this computer that are `localhost` on the device too"),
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

    async fn open(&self, config: Option<&serde_json::value::RawValue>, _: Events) -> Result<Phone> {
        let setup: Setup = config.map(|config| from_json(Some(config))).transpose()?.unwrap_or_default();
        let mut options: Options = setup.options.map(|options| from_json(Some(&options))).transpose()?.unwrap_or_default();
        let serials = named(&setup.env, options.serial.take());
        let wanted = Wanted { serials: &serials, avd: options.avd.as_deref(), at_most: options.devices.unwrap_or(1) };
        let device = self.pool.take(&wanted).await?;
        let phone = Phone::begin(&device, &self.pool, setup.directory, options, setup.timeout.map(Duration::from_millis)).await;
        if phone.is_err() {
            self.pool.give_back(&device).await;
        }
        phone
    }

    async fn call(&self, phone: &Phone, action: &str, params: Option<&serde_json::value::RawValue>) -> Result<Json> {
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        if action == VIEW {
            let mut seen = view(&*phone.device, "The phone").await?;
            seen.lines.splice(..0, phone.crashes().await);
            return to_json(&seen);
        }
        if let Some(answer) = phone.for_other_clients(action, &usage).await? {
            return to_json(&answer);
        }
        if ACTIONS.iter().any(|(_, name, _)| *name == action) {
            return to_json(&phases::spend(phases::START, phone.answer(action, &usage)).await?);
        }
        to_json(&answer(&*phone.device, action, &usage, &phone.directory).await?)
    }

    async fn close(&self, phone: &Phone) -> Result<()> {
        let mut is_closed = phone.is_closed.lock().await;
        if !std::mem::replace(&mut *is_closed, true) {
            let _ = phone.device.end_film(None).await;
            let stopped = if phone.leaves_running { Ok(()) } else { phone.stop().await };
            phone.pool.give_back(&phone.device).await;
            stopped?;
        }
        Ok(())
    }

    async fn shutdown(&self) {
        self.pool.stop().await;
    }
}

/// The short names of permissions, and what those of Android have in them.
const PERMISSIONS: &[(&str, &str)] = &[
    ("location", "LOCATION"),
    ("camera", "CAMERA"),
    ("contacts", "CONTACTS"),
    ("phone", "PHONE|CALL"),
    ("microphone", "RECORD_AUDIO"),
    ("bluetooth", "BLUETOOTH"),
    ("storage", "EXTERNAL_STORAGE"),
    ("medialibrary", "READ_MEDIA|EXTERNAL_STORAGE"),
    ("notifications", "POST_NOTIFICATIONS"),
    ("calendar", "CALENDAR"),
    ("sms", "SMS"),
];

/// Makes one word of it for the shell on the device.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Gives an app all that it may ask for. Older versions of Android only do so one by one.
fn granting_all(package: &str) -> String {
    format!("{{ pm grant --all-permissions {package} || {{ {}; }}; }} > /dev/null 2>&1", changing("grant", package, "."))
}

/// Grants or revokes the permissions of an app that are like `known`, except those that it has for good, which are named
/// twice. Android forgets for a moment whether an emptied app has the others, but not that it asks for them.
fn changing(command: &str, package: &str, known: &str) -> String {
    let known = quoted(known);
    format!(
        "dumpsys package {package} | sed -n '/requested permissions:/,/User [0-9]*:/{{p;/User [0-9]*:/q;}}' | \
         grep -oE 'android.permission.[A-Z_]+' | sort | uniq -u | grep -E {known} | \
         while read p; do pm {command} {package} $p < /dev/null; done"
    )
}

impl Phone {
    async fn begin(
        device: &Arc<Device>,
        pool: &Arc<Pool>,
        directory: PathBuf,
        options: Options,
        limit: Option<Duration>,
    ) -> Result<Self> {
        device.prepare().await?;
        let grants = options.app.is_some() && !options.ask_permissions;
        let package = match &options.app {
            Some(app) => {
                let app = directory.join(app);
                if options.leaves_running {
                    device.look_again(&app).await?;
                }
                Some(device.install(&app).await?)
            }
            None => options.package,
        };
        for port in options.ports {
            device.reverse(port).await?;
        }
        let since = device.adb.shell("date '+%m-%d %H:%M:%S.000'").await?.trim().to_owned();
        let phone = Self {
            device: Arc::clone(device),
            pool: Arc::clone(pool),
            directory,
            package,
            activity: options.activity,
            grants,
            since,
            leaves_running: options.leaves_running,
            is_closed: Mutex::default(),
        };
        if grants && (options.keep_data || options.waits) {
            phone.allow(phone.package()?, &json!({ "all": "allow" })).await?;
        }
        if phone.package.is_some() && !options.waits {
            phone.launch_within(limit, !options.keep_data).await?;
        }
        Ok(phone)
    }

    fn package(&self) -> Result<&str> {
        self.package.as_deref().ok_or_else(|| PluginError::invalid("androidOptions needs an `app` or a `package` for this"))
    }

    /// Starts the app for a test that has this much time. Android itself waits for ever for an app that gets no process.
    async fn launch_within(&self, limit: Option<Duration>, clear: bool) -> Result<()> {
        let start = self.launch(clear, None);
        let Some(limit) = limit else { return start.await };
        timeout(limit, start).await.unwrap_or_else(|_| {
            let package = self.package()?;
            let limit = limit.as_millis();
            Err(PluginError::timeout(format!("the app {package} did not start within {limit} ms, the time the test has")))
        })
    }

    async fn launch(&self, clear: bool, url: Option<&str>) -> Result<()> {
        if clear {
            self.device.is_for_tests(self.package()?, "empty").await?;
        }
        let package = quoted(self.package()?);
        let before = if clear {
            // Which takes the permissions too.
            let grant = if self.grants { granting_all(&package) } else { "true".to_owned() };
            format!("pm clear {package} > /dev/null && {{ {grant}; true; }} && ")
        } else {
            // Like someone who leaves the app before closing it: apps save what they have when that happens.
            "am start -W -a android.intent.action.MAIN -c android.intent.category.HOME > /dev/null; ".to_owned()
        };
        let what = match (url, &self.activity) {
            (Some(url), _) => format!("-a android.intent.action.VIEW -d {} -p {package}", quoted(url)),
            (None, Some(activity)) => format!("-n {package}/{}", quoted(activity)),
            (None, None) => format!("-n \"$(cmd package resolve-activity --brief {package} | tail -n 1)\""),
        };
        // In a new task, or what another app put on top of the last one would still be there.
        let start = format!("am start -S -W -f 0x10008000 {what}");
        let said = self.start(self.package()?, &before, &start).await?;
        let said = said.stdout + &said.stderr;
        // On a slow device it is still on its way after the time that Android gives it.
        if said.contains("Status: ok") || said.contains("Status: timeout") {
            return Ok(());
        }
        Err(PluginError::invalid(format!("the app {package} did not start: {}", said.trim())))
    }

    /// Android takes the screens of an emptied app away up to a second later, and the new process with them when that has
    /// just begun. Then `am start` waits for a process that nobody starts.
    async fn start(&self, package: &str, before: &str, start: &str) -> Result<Output> {
        let adb = &self.device.adb;
        let first = format!("{before}{start}");
        let mut starting = Box::pin(adb.run(&first));
        loop {
            if let Ok(said) = timeout(Duration::from_secs(2), &mut starting).await {
                return said;
            }
            if has_lost_its_process(&adb.run("ps -A -o ARGS; dumpsys activity activities").await?.stdout, package) {
                starting = Box::pin(adb.run(start));
            }
        }
    }

    async fn clear(&self, package: &str) -> Result<()> {
        self.device.is_for_tests(package, "empty").await?;
        let said = self.device.adb.run(&format!("pm clear {}", quoted(package))).await?;
        if said.stdout.contains("Success") {
            return Ok(());
        }
        Err(PluginError::invalid(format!("cannot clear {package}: {}", (said.stdout + &said.stderr).trim())))
    }

    /// Gives an app permissions, or takes them away: `{ all: 'allow', camera: 'deny' }`.
    async fn allow(&self, package: &str, wanted: &Value) -> Result<()> {
        let name = quoted(package);
        let mut lines = Vec::new();
        for (permission, state) in wanted.as_object().into_iter().flatten() {
            let command = if state == "allow" { "grant" } else { "revoke" };
            if permission == "all" && command == "grant" {
                lines.push(granting_all(&name));
                continue;
            }
            let known = if permission == "all" { "." } else { permission };
            let known = PERMISSIONS.iter().find(|(short, _)| *short == known).map_or(known, |(_, pattern)| pattern);
            lines.push(changing(command, &name, known));
        }
        if !lines.is_empty() {
            self.device.is_for_tests(package, "change the permissions of").await?;
        }
        self.device.adb.run(&format!("({}) > /dev/null 2>&1; true", lines.join("; "))).await.map(drop)
    }

    async fn launch_other(&self, wanted: &Value) -> Result<()> {
        let package = wanted["package"].as_str().unwrap_or_default();
        let name = quoted(package);
        if wanted["clear"] == true {
            self.clear(package).await?;
        }
        self.allow(package, &wanted["permissions"]).await?;
        let mut more = String::new();
        for (key, value) in wanted["arguments"].as_object().into_iter().flatten() {
            let (flag, value) = match value {
                Value::Bool(is) => ("--ez", is.to_string()),
                Value::Number(number) if number.is_i64() => ("--ei", number.to_string()),
                Value::Number(number) => ("--ed", number.to_string()),
                _ => ("--es", quoted(value.as_str().unwrap_or(&value.to_string()))),
            };
            more += &format!(" {flag} {} {value}", quoted(key));
        }
        self.device.touched();
        let stop = if wanted["stop"] == false { "" } else { "-S " };
        let activity = format!("$(cmd package resolve-activity --brief {name} | tail -n 1)");
        let start = format!("am start {stop}-W -f 0x10000000 -n \"{activity}\"{more}");
        let said = self.start(package, "", &start).await?;
        let said = said.stdout + &said.stderr;
        if said.contains("Status: ok") || said.contains("Status: timeout") {
            return Ok(());
        }
        Err(PluginError::invalid(format!("the app {package} did not start; is it installed? {}", said.trim())))
    }

    /// Adds each file as a new one, also when it is there already.
    async fn add_media(&self, files: &[PathBuf]) -> Result<()> {
        let adb = &self.device.adb;
        let mut taken: HashSet<String> = HashSet::new();
        taken.extend(adb.run("ls -a /sdcard/Movies /sdcard/Pictures").await?.stdout.lines().map(str::to_owned));
        for file in files {
            let content = tokio::fs::read(file).await;
            let content = content.map_err(|error| PluginError::invalid(format!("cannot read {}: {error}", file.display())))?;
            let is_video = file.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("mp4"));
            let folder = if is_video { "/sdcard/Movies" } else { "/sdcard/Pictures" };
            let name = free_name(file, &taken);
            let path = format!("{folder}/{name}");
            taken.insert(name);
            if self.device.is_real() {
                let undo = quoted(&format!("rm -f {}", quoted(&path)));
                settings::change(adb, &format!("remember {} {undo}", quoted(&path)), "true").await?;
            }
            adb.push(&content, &path).await?;
            self.device.show_in_gallery(&path).await?;
        }
        Ok(())
    }

    async fn stop(&self) -> Result<()> {
        match &self.package {
            Some(package) => self.device.adb.shell(&format!("am force-stop {}", quoted(package))).await.map(drop),
            None => Ok(()),
        }
    }

    /// What was logged since the test began. On a real device only by the app, as the rest is nobody's business.
    async fn logged(&self, form: &str) -> Result<String> {
        let of = if self.device.is_real() {
            let package = self.package()?;
            format!("--uid=$(pm list packages -U {0} | sed -n 's/^package:{0} uid://p')", package)
        } else {
            String::new()
        };
        self.device.adb.shell(&format!("logcat -d -v {form} {of} -T '{}'", self.since)).await
    }

    /// Why the app is gone, if it crashed.
    async fn crashes(&self) -> Vec<String> {
        let logged = self.logged("raw -b crash").await.unwrap_or_default();
        let lines = logged.lines().filter(|line| !line.starts_with("---------"));
        lines.take(15).map(|line| line.replace('\t', "  ")).collect()
    }

    /// What only `everytest appium` asks for, whose clients have their own idea of a screen.
    async fn for_other_clients(&self, action: &str, usage: &Usage) -> Result<Option<Value>> {
        let first = usage.args.first().unwrap_or(&Value::Null);
        Ok(Some(match action {
            "ask" => self.device.ask(first.clone()).await?,
            "about" => json!({ "serial": self.device.adb.serial, "package": self.package }),
            "forward" => {
                let socket = first.as_str().ok_or_else(|| PluginError::invalid("expected the name of a socket"))?;
                self.device.adb.forward(socket).await?.into()
            }
            "fingerprint" => {
                let finger = first.as_u64().ok_or_else(|| PluginError::invalid("expected the number of a finger"))?;
                self.device.adb.emulator(&["finger", "touch", &finger.to_string()]).await?;
                Value::Null
            }
            "showToCamera" => {
                let image = first.as_str().ok_or_else(|| PluginError::invalid("expected the path of an image"))?;
                self.device.adb.emulator(&["virtualscene-image", "table", image]).await?;
                Value::Null
            }
            "endForward" => {
                let port = first.as_u64().ok_or_else(|| PluginError::invalid("expected a port"))?;
                self.device.adb.end_forward(port).await?;
                Value::Null
            }
            "install" => {
                let app = first["app"].as_str().ok_or_else(|| PluginError::invalid("expected { app }"))?;
                let app = self.directory.join(app);
                self.device.look_again(&app).await?;
                let package = self.device.install(&app).await?;
                if first["grants"] == true {
                    self.device.adb.run(&granting_all(&package)).await?;
                }
                package.into()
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
        let adb = &self.device.adb;
        match action {
            "launch" if first["package"].is_string() => self.launch_other(first).await?,
            "launch" => self.launch(first["clear"] == true, first["url"].as_str()).await?,
            "stop" if first.is_string() => drop(adb.shell(&format!("am force-stop {}", quoted(text()?))).await?),
            "stop" => self.stop().await?,
            "clearData" => self.clear(text()?).await?,
            "allow" => self.allow(text()?, usage.args.get(1).unwrap_or(&Value::Null)).await?,
            "setLocation" => {
                let side =
                    |name: &str| first[name].as_f64().ok_or_else(|| PluginError::invalid("expected { latitude, longitude }"));
                let (latitude, longitude) = (side("latitude")?, side("longitude")?);
                // Where Android has no such command, an emulator can be moved, but only an app that listens hears of it.
                if adb.run(&settings::place(latitude, longitude)).await?.code != 0 {
                    adb.emulator(&["geo", "fix", &longitude.to_string(), &latitude.to_string()]).await?;
                }
            }
            "addMedia" => {
                let files = first.as_array().into_iter().flatten().filter_map(Value::as_str);
                self.add_media(&files.map(|file| self.directory.join(file)).collect::<Vec<_>>()).await?;
            }
            "openUrl" => {
                adb.shell(&format!("am start -W -a android.intent.action.VIEW -d {}", quoted(text()?))).await?;
            }
            "shell" => {
                let adb::Output { stdout, stderr, code } = adb.run(text()?).await?;
                return Ok(json!({ "stdout": stdout, "stderr": stderr, "exitCode": code }));
            }
            "setOrientation" => {
                let rotation = match text()? {
                    "portrait" => 0,
                    "landscape" | "landscape-left" => 1,
                    "upside-down" => 2,
                    "landscape-right" => 3,
                    other => return Err(PluginError::invalid(format!("expected portrait or landscape, not {other}"))),
                };
                let notes = "setting system accelerometer_rotation; setting system user_rotation";
                let settle = "settings put system accelerometer_rotation 0";
                settings::change(adb, notes, &format!("{settle}; settings put system user_rotation {rotation}")).await?;
            }
            "setColorScheme" => {
                let night = if either("dark", "light")? { "yes" } else { "no" };
                // The command writes both settings, also where there were none.
                let notes = r#"was=$(cmd uimode night); remember night "cmd uimode night ${was##* }"
                    setting secure ui_night_mode; setting secure ui_night_mode_custom_type"#;
                settings::change(adb, notes, &format!("cmd uimode night {night}")).await?;
            }
            "setOffline" => {
                let state = if first == &Value::Bool(false) { "disable" } else { "enable" };
                if state == "enable" && adb.is_wireless() {
                    let why = format!("{} is reached over the network, which this would cut; use a cable", adb.serial);
                    return Err(PluginError::invalid(why));
                }
                let notes =
                    r#"was=$(cmd connectivity airplane-mode); remember airplane "cmd connectivity airplane-mode ${was%d}""#;
                settings::change(adb, notes, &format!("cmd connectivity airplane-mode {state}")).await?;
            }
            "colorScheme" => {
                let is_dark = adb.shell("cmd uimode night").await?.contains("yes");
                return Ok(if is_dark { "dark" } else { "light" }.into());
            }
            "isOffline" => return Ok((adb.shell("cmd connectivity airplane-mode").await?.trim() == "enabled").into()),
            "activity" => {
                let said = adb.shell("dumpsys activity activities | grep -m 1 -E 'topResumedActivity|ResumedActivity:'").await?;
                return Ok(said.split_whitespace().find(|word| word.contains('/')).map(|name| name.trim_end_matches('}')).into());
            }
            "logs" => return Ok(self.logged("brief").await?.into()),
            other => return Err(PluginError::unsupported(other)),
        }
        Ok(Value::Null)
    }
}

/// The name of a file, with a number when there is one of that name.
fn free_name(file: &Path, taken: &HashSet<String>) -> String {
    let part = |part: Option<&OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let (name, stem, extension) = (part(file.file_name()), part(file.file_stem()), part(file.extension()));
    let numbered = (1..).map(|number| format!("{stem} ({number}).{extension}"));
    std::iter::once(name).chain(numbered).find(|name| !taken.contains(name)).unwrap_or_default()
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let mut arguments = std::env::args().skip(1);
    if let (Some(ports::KEEPER), Some(serial)) = (arguments.next().as_deref(), arguments.next()) {
        ports::keep(serial).await;
        return Ok(());
    }
    serve(Android::default()).await
}

/// Whether a screen of the app is there and the process that it belongs to is not.
fn has_lost_its_process(said: &str, package: &str) -> bool {
    let mut lines = said.lines().map(str::trim);
    let screen = format!(" {package}/");
    // One that is about to go ends in ` f}`.
    let is_screen = |line: &str| line.starts_with("* Hist ") && line.contains(&screen) && !line.contains(" f}");
    lines.by_ref().any(is_screen)
        && lines
            .find_map(|line| line.split_once("processName="))
            .is_some_and(|(_, process)| !said.lines().any(|line| line.trim() == process))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn gives_every_picture_a_name_of_its_own() {
        let mut taken = HashSet::from(["teal.png".to_owned(), "gold.png".to_owned()]);
        for wanted in ["teal (1).png", "teal (2).png"] {
            let name = free_name(Path::new("media/teal.png"), &taken);
            assert_eq!(name, wanted);
            taken.insert(name);
        }
        assert_eq!(free_name(Path::new("red.png"), &taken), "red.png");
    }

    /// What a phone with Android 14 said while a start did not come back.
    const STUCK: &str = "
ARGS
system_server
ACTIVITY MANAGER ACTIVITIES (dumpsys activity activities)
  * Task{2387d91 #16 type=standard A=10192:org.example.shop U=0 visible=true sz=1}
    * Hist  #0: ActivityRecord{9c1e02a u0 org.example.shop/.Shop t16}
      packageName=org.example.shop processName=org.example.shop
";

    #[test]
    fn an_app_whose_process_was_taken_is_told_from_a_slow_one() {
        assert!(has_lost_its_process(STUCK, "org.example.shop"));
        assert!(!has_lost_its_process(&STUCK.replace("system_server", "org.example.shop"), "org.example.shop"));
        assert!(!has_lost_its_process(&STUCK.replace(" t16}", " t16 f}"), "org.example.shop"));
        assert!(!has_lost_its_process(STUCK, "org.example"));
    }

    /// What Android says of an app that was just emptied: it may know nothing about its permissions for a moment.
    const EMPTIED: &str = "
  Package [org.example.shop] (5ef0af1):
    declared permissions:
      android.permission.OWN: prot=signature
    requested permissions:
      android.permission.CAMERA
      android.permission.READ_SMS: restricted=true
      android.permission.INTERNET
    install permissions:
      android.permission.INTERNET: granted=true
    User 0: ceDataInode=1 installed=true
      gids=[3003]
      runtime permissions:
Hidden system packages:
  Package [org.example.shop] (1db3477):
    requested permissions:
      android.permission.CAMERA
    User 0: ceDataInode=0 installed=true
";

    #[test]
    fn an_emptied_app_gets_what_it_asks_for() {
        let script = format!("dumpsys() {{ cat; }}; pm() {{ echo \"$@\"; }}; {}", changing("grant", "org.example.shop", "."));
        let mut shell = std::process::Command::new("sh");
        let mut shell =
            shell.args(["-c", &script]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        std::io::Write::write_all(&mut shell.stdin.take().unwrap(), EMPTIED.as_bytes()).unwrap();
        let said = String::from_utf8(shell.wait_with_output().unwrap().stdout).unwrap();
        assert_eq!(
            said,
            "grant org.example.shop android.permission.CAMERA\ngrant org.example.shop android.permission.READ_SMS\n"
        );
    }
}
