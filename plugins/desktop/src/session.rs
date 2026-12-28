//! One app for one test.

use std::{
    collections::HashMap,
    env,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use everytest_app_sdk::{Driver, actions, answer, find, view};
use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setup, Usage, VIEW, View, from_json, to_json,
};
use serde::Deserialize;
use serde_json::Value;
use tokio::{process::Command, sync::RwLock};

use crate::{
    app::{App, Start},
    ax,
};

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Act, "launch", "End the app and start it again"),
    (ActionKind::Act, "stop", "End the app"),
    (ActionKind::Act, "menu", "Choose something in the menu bar, such as menu('File', 'New')"),
    (ActionKind::Act, "openMenu", "Open the context menu of what was selected, as the right button does"),
    (ActionKind::Read, "logs", "What the app wrote to its output since it began"),
];

/// The option `desktopOptions`.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    /// A program, or a directory that ends in `.app`.
    app: Option<PathBuf>,
    args: Vec<String>,
    env: HashMap<String, String>,
}

pub struct Desktop;

pub struct Session {
    directory: PathBuf,
    program: PathBuf,
    options: Options,
    app: RwLock<Option<App>>,
}

impl Plugin for Desktop {
    type Session = Session;

    fn name(&self) -> &str {
        "desktop"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        let action = |(kind, name, about): &(ActionKind, &str, &str)| Action {
            name: (*name).into(),
            description: (*about).into(),
            kind: *kind,
        };
        actions().into_iter().chain(ACTIONS.iter().map(action)).collect()
    }

    async fn open(&self, config: Option<&serde_json::value::RawValue>, _: Events) -> Result<Session> {
        if !ax::is_allowed() {
            return Err(PluginError::invalid(
                "macOS does not let this terminal use other apps; allow it in System Settings › Privacy & Security › Accessibility",
            ));
        }
        let setup: Setup = config.map(|config| from_json(Some(config))).transpose()?.unwrap_or_default();
        let options: Options = setup.options.map(|options| from_json(Some(&options))).transpose()?.unwrap_or_default();
        let app = options.app.as_ref().ok_or_else(|| PluginError::invalid("desktopOptions needs an `app`"))?;
        let program = program_of(&setup.directory.join(app)).await?;
        let session = Session { directory: setup.directory, program, options, app: RwLock::default() };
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
            session.stop().await;
            return to_json(&());
        }
        let app = session.app.read().await;
        let app = app.as_ref().ok_or_else(|| PluginError::closed("the app was stopped"))?;
        match action {
            VIEW => to_json(&session.view(app).await?),
            "logs" => to_json(&app.logs()),
            "menu" => {
                let path: Option<Vec<_>> = usage.args.iter().map(|name| name.as_str().map(ToOwned::to_owned)).collect();
                let path = path.filter(|path| !path.is_empty());
                to_json(&app.choose(path.ok_or_else(|| PluginError::invalid("menu() needs the names on the way"))?).await?)
            }
            "openMenu" => {
                // Waits until it is there.
                answer(app, "toBeVisible", &usage, &session.directory).await?;
                let screen = app.look().await?;
                let found = find(&screen, &usage.target)?;
                let place = found.first().map(|element| screen.elements[*element].area.middle());
                to_json(&app.open_menu(place.ok_or_else(|| PluginError::closed("it is gone"))?).await?)
            }
            _ => to_json(&answer(app, action, &usage, &session.directory).await?),
        }
    }

    async fn close(&self, session: &Session) -> Result<()> {
        session.stop().await;
        Ok(())
    }
}

impl Session {
    async fn stop(&self) {
        if let Some(app) = self.app.write().await.take() {
            app.stop().await;
        }
    }

    async fn launch(&self) -> Result<()> {
        static LAUNCHED: AtomicU64 = AtomicU64::new(0);
        self.stop().await;
        let number = LAUNCHED.fetch_add(1, Ordering::Relaxed);
        let start = Start {
            program: &self.program,
            args: &self.options.args,
            env: &self.options.env,
            directory: &self.directory,
            log: env::temp_dir().join(format!("everytest-desktop-{}-{number}.log", std::process::id())),
        };
        *self.app.write().await = Some(App::start(start).await?);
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
        if !logs.is_empty() {
            seen.lines.push("What it wrote:".into());
            seen.lines.extend(logs[logs.len().saturating_sub(LAST)..].iter().map(|line| format!("  {line}")));
        }
        Ok(seen)
    }
}

/// What to run of an app.
async fn program_of(app: &Path) -> Result<PathBuf> {
    if !app.exists() {
        return Err(PluginError::invalid(format!("there is no app at {}", app.display())));
    }
    if !app.is_dir() {
        return Ok(app.to_owned());
    }
    let about =
        Command::new("/usr/bin/plutil").args(["-convert", "json", "-o", "-"]).arg(app.join("Contents/Info.plist")).output();
    let about: Value = serde_json::from_slice(&about.await.map_err(PluginError::internal)?.stdout).unwrap_or_default();
    let name = about["CFBundleExecutable"].as_str();
    let name = name.ok_or_else(|| PluginError::invalid(format!("{} does not say what to run", app.display())))?;
    Ok(app.join("Contents/MacOS").join(name))
}
