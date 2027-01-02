//! One app for one test.

use std::{
    collections::HashMap,
    env,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use everytest_app_sdk::{Driver, actions, answer, film_actions, film_goes_to, film_went_to, find, view};
use everytest_plugin_sdk::{
    Action, ActionKind, END_FILM, Events, FILM, Json, Plugin, PluginError, Result, Setting, Setup, Usage, VIEW, View, from_json,
    settings, to_json,
};
use serde::Deserialize;
use tokio::{sync::RwLock, time::Instant};

use crate::{app::App, film::Films, start::Start};

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Act, "launch", "End the app and start it again"),
    (ActionKind::Act, "stop", "End the app"),
    (ActionKind::Act, "menu", "Choose something in the menu bar, such as menu('File', 'New')"),
    (ActionKind::Act, "openMenu", "Open the context menu of what was selected, as the right button does"),
    (ActionKind::Act, "setClipboard", "Put a text on the clipboard that this app has for itself"),
    (ActionKind::Read, "clipboard", "The text on the clipboard that this app has for itself"),
    (ActionKind::Read, "logs", "What the app wrote to its output since it began"),
];

/// The option `desktopOptions`.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    /// A program, or on a Mac a directory that ends in `.app`.
    app: Option<PathBuf>,
    args: Vec<String>,
    env: HashMap<String, String>,
    /// Whether its windows are on the screen. The app in front stays there. On Windows and Linux they never are.
    shown: bool,
    /// What it shows its windows on: `x11` or `wayland`.
    #[cfg(target_os = "linux")]
    display: crate::linux::Kind,
}

pub struct Desktop;

pub struct Session {
    directory: PathBuf,
    path: PathBuf,
    options: Options,
    app: RwLock<Option<App>>,
    films: Films,
}

impl Plugin for Desktop {
    type Session = Session;

    fn name(&self) -> &str {
        "desktop"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("app", "A program, or on a Mac a folder that ends in `.app`"),
            ("args", "What it is started with"),
            ("env", "Added to its environment"),
            ("shown", "Whether its windows are on the screen"),
            #[cfg(target_os = "linux")]
            ("display", "What it shows its windows on: `x11` or `wayland`"),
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

    async fn open(&self, config: Option<&serde_json::value::RawValue>, _: Events) -> Result<Session> {
        let setup: Setup = config.map(|config| from_json(Some(config))).transpose()?.unwrap_or_default();
        let options: Options = setup.options.map(|options| from_json(Some(&options))).transpose()?.unwrap_or_default();
        #[cfg(target_os = "macos")]
        if !crate::ax::is_allowed() {
            return Err(PluginError::invalid(
                "macOS does not let this terminal use other apps; allow it in System Settings › Privacy & Security › Accessibility",
            ));
        }
        #[cfg(windows)]
        if options.shown {
            return Err(PluginError::invalid(
                "on Windows apps run on a desktop that nobody sees, and desktopOptions: { shown: true } cannot change that",
            ));
        }
        #[cfg(target_os = "linux")]
        if options.shown {
            return Err(PluginError::invalid(
                "on Linux each app has a display of its own that nobody sees, and desktopOptions: { shown: true } cannot change that",
            ));
        }
        let app = options.app.as_ref().ok_or_else(|| PluginError::invalid("desktopOptions needs an `app`"))?;
        let app = setup.directory.join(app);
        if !app.exists() {
            return Err(PluginError::invalid(format!("there is no app at {}", app.display())));
        }
        let session = Session { directory: setup.directory, path: app, options, app: RwLock::default(), films: Films::default() };
        session.launch().await?;
        Ok(session)
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&serde_json::value::RawValue>) -> Result<Json> {
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        if action == "launch" {
            session.launch().await?;
            return to_json(&());
        }
        if action == "stop" {
            session.stop(true).await;
            return to_json(&());
        }
        match action {
            FILM | "startRecording" => {
                #[cfg(target_os = "macos")]
                crate::picture::may_be_taken()?;
                return to_json(&session.films.begin());
            }
            END_FILM | "stopRecording" => {
                let to = film_goes_to(action, &usage, &session.directory, "webm").await?;
                session.films.end(to.clone()).await?;
                return to_json(&film_went_to(action, to.as_deref())?);
            }
            _ => {}
        }
        let app = session.app.read().await;
        let app = app.as_ref().ok_or_else(|| PluginError::closed("the app was stopped"))?;
        match action {
            VIEW => to_json(&session.view(app).await?),
            "logs" => to_json(&app.logs()),
            #[cfg(target_os = "linux")]
            "clipboard" => to_json(&app.clipboard().await?),
            #[cfg(not(target_os = "linux"))]
            "clipboard" => to_json(&*app.clipboard.lock().unwrap()),
            "setClipboard" => {
                let text = usage.args.first().and_then(|text| text.as_str());
                let text = text.ok_or_else(|| PluginError::invalid("setClipboard() needs a text"))?;
                #[cfg(target_os = "linux")]
                app.set_clipboard(text).await?;
                #[cfg(not(target_os = "linux"))]
                text.clone_into(&mut app.clipboard.lock().unwrap());
                to_json(&())
            }
            "menu" => {
                let path: Option<Vec<_>> = usage.args.iter().map(|name| name.as_str().map(ToOwned::to_owned)).collect();
                let path = path.filter(|path| !path.is_empty());
                let path = path.ok_or_else(|| PluginError::invalid("menu() needs the names on the way"))?;
                to_json(&app.choose(path, Instant::now() + Duration::from_millis(usage.timeout)).await?)
            }
            "openMenu" => {
                // Waits until it is there.
                answer(app, "toBeVisible", &usage, &session.directory).await?;
                let screen = app.look().await?;
                let found = find(&screen, &usage.target)?;
                let element = found.first().ok_or_else(|| PluginError::closed("it is gone"))?;
                to_json(&app.open_menu(*element).await?)
            }
            _ => to_json(&answer(app, action, &usage, &session.directory).await?),
        }
    }

    async fn close(&self, session: &Session) -> Result<()> {
        session.stop(false).await;
        Ok(())
    }
}

impl Session {
    async fn stop(&self, may_start_again: bool) {
        if let Some(app) = self.app.write().await.take() {
            // A film that broke off says so when it ends.
            _ = self.films.leave().await;
            app.stop(may_start_again).await;
        }
    }

    async fn launch(&self) -> Result<()> {
        static LAUNCHED: AtomicU64 = AtomicU64::new(0);
        self.stop(true).await;
        let number = LAUNCHED.fetch_add(1, Ordering::Relaxed);
        let log = env::temp_dir().join(format!("everytest-desktop-{}-{number}.log", std::process::id()));
        let start = Start {
            app: &self.path,
            args: &self.options.args,
            env: &self.options.env,
            directory: &self.directory,
            log: &log,
            #[cfg(target_os = "macos")]
            shown: self.options.shown,
            #[cfg(target_os = "linux")]
            display: self.options.display,
        };
        let app = App::start(start).await?;
        self.films.point_at(app.camera());
        *self.app.write().await = Some(app);
        Ok(())
    }

    async fn view(&self, app: &App) -> Result<View> {
        const LAST: usize = 10;
        let logs = app.logs();
        let logs: Vec<_> = logs.lines().collect();
        let mut seen = match app.farewell() {
            Some(farewell) => View { title: "The app".into(), lines: vec![farewell], ..View::default() },
            None => view(app, "The app").await?,
        };
        #[cfg(target_os = "macos")]
        if app.farewell().is_some() {
            let calls = app.last_calls().await;
            seen.lines.extend((!calls.is_empty()).then(|| "Where it crashed:".into()));
            seen.lines.extend(calls);
        }
        if !logs.is_empty() {
            seen.lines.push("What it wrote:".into());
            seen.lines.extend(logs[logs.len().saturating_sub(LAST)..].iter().map(|line| format!("  {line}")));
        }
        Ok(seen)
    }
}
