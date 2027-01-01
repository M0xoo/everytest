//! Finding, launching and stopping Firefox.

use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use everytest_web::{INJECTED, WORLD};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::{Child, Command},
    sync::Mutex,
    time::timeout,
};

use crate::{bidi::Bidi, page::Tree};

/// What our own script and those of the test use to reach us.
pub const CHANNEL: &str = "everytest";
const EVENTS: &[&str] = &["browsingContext", "input", "log", "network", "script"];
/// How long a browser may take to say where it listens. The first start on a computer is slow.
const ANNOUNCEMENT: Duration = Duration::from_secs(60);

/// Firefox adds those that every automated browser needs on its own.
const PREFERENCES: &[(&str, &str)] = &[
    ("browser.chrome.site_icons", "false"),
    ("browser.download.folderList", "2"),
    // A list of what earlier tests typed would open over the page and take the next click.
    ("browser.formfill.enable", "false"),
    ("browser.link.open_newwindow", "2"),
    ("browser.link.open_newwindow.restriction", "0"),
    // Each window would get such a page ready.
    ("browser.newtab.preload", "false"),
    ("browser.newtabpage.enabled", "false"),
    ("browser.sessionhistory.max_total_viewers", "0"),
    ("browser.shell.checkDefaultBrowser", "false"),
    ("browser.startup.homepage", "\"about:blank\""),
    ("browser.startup.homepage_override.mstone", "\"ignore\""),
    ("browser.startup.page", "0"),
    ("datareporting.policy.dataSubmissionEnabled", "false"),
    ("devtools.jsonview.enabled", "false"),
    ("dom.disable_open_during_load", "false"),
    ("dom.events.testing.asyncClipboard", "true"),
    // Input goes through the window, or frames of other sites never hear of it.
    ("remote.events.async.mouse.enabled", "true"),
    ("remote.events.async.touch.enabled", "true"),
    // A tap would wait for a second one, which makes the page larger.
    ("apz.allow_double_tap_zooming", "false"),
    ("remote.events.async.wheel.enabled", "true"),
    ("signon.autofillForms", "false"),
    ("signon.rememberSignons", "false"),
    ("toolkit.telemetry.reportingpolicy.firstRun", "false"),
    ("ui.prefersReducedMotion", "0"),
    ("ui.systemUsesDarkTheme", "0"),
    ("ui.useOverlayScrollbars", "1"),
];

/// Has the first document of a window that a page opened wait until we know the window and have set it up.
/// The menu of the right mouse button stays away: nobody closes it, and it would take the clicks that are for the page.
pub const HOLD: &str = "() => {
    ChromeUtils.unregisterWindowActor('ContextMenu');
    const ready = new Set();
    const isReady = (page) => page.isDiscarded || ready.has(String(page.browserId));
    const observe = (subject, topic, id) => {
        if (topic === 'everytest-ready') return void ready.add(id);
        const { loadInfo } = subject.QueryInterface(Ci.nsIChannel);
        if (loadInfo.externalContentPolicyType !== Ci.nsIContentPolicy.TYPE_DOCUMENT) return;
        const page = loadInfo.targetBrowsingContext;
        if (page?.crossGroupOpener && !isReady(page)) Services.tm.spinEventLoopUntil('everytest', () => isReady(page));
    };
    for (const topic of ['http-on-opening-request', 'everytest-ready']) Services.obs.addObserver(observe, topic);
}";

/// Which browser it is and how it is started.
#[derive(Clone, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Launch {
    /// Its maker calls it `firefox`, or by one of its variants, such as `firefox-beta`.
    channel: Option<String>,
    executable: Option<PathBuf>,
    headed: bool,
    /// Tells it from others that are started the same way.
    start: Option<u64>,
    args: Vec<String>,
    /// Replaces our own environment.
    env: Option<BTreeMap<String, String>>,
}

pub struct Browser {
    pub bidi: Arc<Bidi>,
    /// The page it started with, whose window stays when all others are gone.
    pub first: String,
    process: Mutex<Child>,
    profile: PathBuf,
}

impl Browser {
    pub async fn launch(launch: &Launch) -> Result<Self> {
        static LAUNCHED: AtomicUsize = AtomicUsize::new(0);
        let executable = launch.executable()?;
        let number = LAUNCHED.fetch_add(1, Ordering::Relaxed);
        let profile = env::temp_dir().join(format!("everytest-firefox-{}-{number}", std::process::id()));
        // A folder for downloads that the system makes itself cannot be removed again.
        fs::create_dir_all(profile.join("Downloads")).map_err(PluginError::internal)?;
        let mut preferences: String =
            PREFERENCES.iter().map(|(name, value)| format!("user_pref(\"{name}\", {value});\n")).collect();
        // What nobody accepts begins there before it is refused.
        preferences += &format!("user_pref(\"browser.download.dir\", {});\n", json!(profile));
        fs::write(profile.join("user.js"), preferences).map_err(PluginError::internal)?;
        let started = async {
            let mut process = spawn(&executable, launch, &profile)
                .map_err(|error| PluginError::internal(format!("{}: {error}", executable.display())))?;
            let bidi = join(&mut process).await?;
            let Tree { contexts } = bidi.request("browsingContext.getTree", json!({ "maxDepth": 0 })).await?;
            let first = contexts.into_iter().next().ok_or_else(|| PluginError::internal("the browser has no page"))?;
            Ok((bidi, first.context, process))
        };
        match started.await {
            Ok((bidi, first, process)) => Ok(Self { bidi, first, process: Mutex::new(process), profile }),
            Err(error) => {
                let _ = fs::remove_dir_all(&profile);
                Err(error)
            }
        }
    }

    pub async fn stop(&self) {
        self.bidi.hang_up();
        // Killing it fails only when it is already gone.
        let _ = self.process.lock().await.kill().await;
        let _ = fs::remove_dir_all(&self.profile);
    }
}

fn spawn(executable: &Path, launch: &Launch, profile: &Path) -> std::io::Result<Child> {
    let mut command = Command::new(executable);
    if let Some(env) = &launch.env {
        command.env_clear().envs(env);
    }
    if !launch.headed {
        command.arg("--headless");
    }
    if cfg!(target_os = "macos") {
        // It ends at once where it may not have a folder in the user's own.
        command.env("CFFIXED_USER_HOME", profile);
    }
    command
        .args(["--no-remote", "--remote-debugging-port=0", "--remote-allow-system-access", "--profile"])
        .arg(profile)
        .args(&launch.args)
        // Newer versions ask for this instead of the flag.
        .env("MOZ_REMOTE_ALLOW_SYSTEM_ACCESS", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
}

async fn join(process: &mut Child) -> Result<Arc<Bidi>> {
    let errors = process.stderr.take().ok_or_else(|| PluginError::internal("the browser has no error output"))?;
    let mut lines = BufReader::new(errors).lines();
    let announced = async {
        let mut said = Vec::new();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some((_, address)) = line.split_once("WebDriver BiDi listening on ") {
                return Ok(address.trim().to_owned());
            }
            said.push(line);
        }
        Err(PluginError::internal(format!("the browser ended before it could be joined: {}", said.join("\n"))))
    };
    let late = |_| PluginError::timeout("the browser did not say where it can be joined");
    let address = timeout(ANNOUNCEMENT, announced).await.map_err(late)??;
    tokio::spawn(async move {
        // It would stop at a full pipe.
        let mut rest = lines.into_inner();
        let mut unread = [0; 4096];
        while matches!(rest.read(&mut unread).await, Ok(length) if length > 0) {}
    });
    let bidi = Bidi::connect(&format!("{}/session", address.replacen("ws", "http", 1))).await?;
    let wanted = json!({ "alwaysMatch": { "unhandledPromptBehavior": { "default": "ignore" } } });
    bidi.request::<Value>("session.new", json!({ "capabilities": wanted })).await?;
    // The names of frames are nowhere else to be found.
    let script = format!("(tell) => {{ {INJECTED}\nif (window.parent !== window) tell(window.name); }}");
    let channel = json!([{ "type": "channel", "value": { "channel": CHANNEL } }]);
    let sent = [
        bidi.send("session.subscribe", json!({ "events": EVENTS })),
        bidi.send("script.addPreloadScript", json!({ "functionDeclaration": script, "arguments": channel, "sandbox": WORLD })),
        // Without this it would open a dialog that nobody sees.
        bidi.send("network.addIntercept", json!({ "phases": ["authRequired"] })),
    ];
    for reply in sent {
        reply.await?;
    }
    let Tree { contexts } = bidi.request("browsingContext.getTree", json!({ "moz:scope": "chrome", "maxDepth": 0 })).await?;
    let first = contexts.first().ok_or_else(|| PluginError::internal("the browser has no window"))?;
    let hold = json!({ "functionDeclaration": HOLD, "awaitPromise": false, "target": { "context": first.context } });
    let answer: Value = bidi.request("script.callFunction", hold).await?;
    if let Some(problem) = answer["exceptionDetails"]["text"].as_str() {
        return Err(PluginError::internal(problem));
    }
    Ok(bidi)
}

impl Launch {
    fn executable(&self) -> Result<PathBuf> {
        let missing = |what: String| PluginError::invalid(format!("{what}; set EVERYTEST_FIREFOX to the browser to use"));
        if let Some(executable) = &self.executable {
            return Ok(executable.clone());
        }
        if self.channel.is_none()
            && let Some(path) = env::var_os("EVERYTEST_FIREFOX")
        {
            return Ok(path.into());
        }
        let channel = self.channel.as_deref().unwrap_or("firefox");
        let known = places(channel).ok_or_else(|| missing(format!("there is no Firefox called \"{channel}\"")))?;
        let found = known.iter().map(PathBuf::from).find(|path| path.is_file());
        found.ok_or_else(|| missing(format!("no Firefox found at {}", known.join(" or "))))
    }
}

/// Where the system keeps a browser.
fn places(channel: &str) -> Option<Vec<String>> {
    let (title, name) = match channel {
        "firefox" => ("Firefox", "firefox"),
        "firefox-beta" => ("Firefox", "firefox-beta"),
        "firefox-devedition" => ("Firefox Developer Edition", "firefox-devedition"),
        "firefox-nightly" => ("Firefox Nightly", "firefox-nightly"),
        _ => return None,
    };
    Some(if cfg!(target_os = "macos") {
        vec![format!("/Applications/{title}.app/Contents/MacOS/firefox")]
    } else {
        vec![
            format!("/usr/bin/{name}"),
            format!("/usr/lib/{name}/firefox"),
            format!("/opt/{name}/firefox"),
            format!("/snap/bin/{name}"),
        ]
    })
}
