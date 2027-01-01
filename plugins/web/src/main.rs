//! Drives web pages as if they were the screens of an app: by what they show, not by how they are built.

mod browser;

use std::{path::PathBuf, sync::Arc};

use browser::Browser;
use everytest_app_sdk::{Driver, actions, answer, film_actions, view};
use everytest_chromium::Chromium;
use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setup, Usage, VIEW, from_json, serve, to_json,
};
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use tokio::sync::Mutex;

/// What only the web has.
const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Act, "launch", "Open the address `package`; { clear } to forget what its pages stored before"),
    (ActionKind::Act, "clearData", "Forget what the pages of an address stored"),
    (ActionKind::Act, "openUrl", "Open an address"),
    (ActionKind::Act, "back", "Go back to the page before"),
    (ActionKind::Act, "scroll", "Scroll the page by { x, y }, as parts of the window"),
    (ActionKind::Act, "setLocation", "Where the browser is; { latitude, longitude }"),
    (ActionKind::Act, "setColorScheme", "`light` or `dark`"),
    (ActionKind::Read, "colorScheme", "Which of them it is"),
];

/// The option `webOptions`.
#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    /// The size of the page.
    viewport: Value,
    /// Whether the window of the test before is used again, with all it stored.
    keep_data: bool,
}

impl Default for Options {
    fn default() -> Self {
        // What Chrome leaves of the 1024 by 768 window that Maestro opens.
        Self { viewport: json!({ "width": 1024, "height": 625 }), keep_data: false }
    }
}

#[derive(Default)]
struct Web {
    chromium: Arc<Chromium>,
    /// Windows that tests are done with, for those that go on where another ended.
    left: Mutex<Vec<(Value, Browser)>>,
}

struct Window {
    /// Gone once the session is closed.
    browser: Mutex<Option<Arc<Browser>>>,
    directory: PathBuf,
    options: Options,
}

impl Window {
    async fn browser(&self) -> Result<Arc<Browser>> {
        self.browser.lock().await.clone().ok_or_else(|| PluginError::closed("the browser window is closed"))
    }
}

impl Plugin for Web {
    type Session = Window;

    fn name(&self) -> &str {
        "web"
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
        actions().into_iter().chain(film_actions()).chain(ACTIONS.iter().map(action)).collect()
    }

    async fn open(&self, config: Option<&RawValue>, events: Events) -> Result<Window> {
        let setup: Setup = config.map(|config| from_json(Some(config))).transpose()?.unwrap_or_default();
        let options: Options = setup.options.map(|options| from_json(Some(&options))).transpose()?.unwrap_or_default();
        let known = {
            let mut left = self.left.lock().await;
            let fits = |(viewport, browser): &(Value, Browser)| *viewport == options.viewport && browser.is_there();
            let known = left.iter().position(fits).filter(|_| options.keep_data);
            known.map(|at| left.remove(at).1)
        };
        let browser = match known {
            Some(browser) => browser,
            None => Browser::open(&self.chromium, &options.viewport, events).await?,
        };
        Ok(Window { browser: Mutex::new(Some(Arc::new(browser))), directory: setup.directory, options })
    }

    async fn call(&self, window: &Window, action: &str, params: Option<&RawValue>) -> Result<Json> {
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        let browser = window.browser().await?;
        if action == VIEW {
            return to_json(&view(&*browser, "The page").await?);
        }
        if !ACTIONS.iter().any(|(_, name, _)| *name == action) {
            usage.target.iter().flat_map(|step| &step.args).for_each(|given| browser.look_for(given));
            return to_json(&answer(&*browser, action, &usage, &window.directory).await?);
        }
        let first = usage.args.first().unwrap_or(&Value::Null);
        let text = |given: &Value| given.as_str().map(ToOwned::to_owned).ok_or_else(|| PluginError::invalid("expected a text"));
        match action {
            "launch" => {
                let address = text(&first["package"])?;
                if first["clear"] == true {
                    browser.clear(&address).await?;
                }
                for (name, value) in first["arguments"].as_object().into_iter().flatten() {
                    browser
                        .act("add_init_script", json!({ "source": format!("globalThis[{}] = {value};", json!(name)) }))
                        .await?;
                }
                // Flows for phones name an app here, and open their pages with links.
                if address.contains("://") || address.starts_with("data:") {
                    browser.go(&address).await?;
                }
            }
            "clearData" => browser.clear(&text(first)?).await?,
            "openUrl" => {
                let address = text(first)?;
                browser.go(&if address.starts_with("http") { address } else { format!("https://{address}") }).await?;
            }
            "back" => browser.back().await?,
            "scroll" => browser.scroll(first["x"].as_f64().unwrap_or(0.0), first["y"].as_f64().unwrap_or(0.0)).await?,
            "setLocation" => {
                browser.act("emulate", json!({ "settings": { "geolocation": first, "permissions": ["geolocation"] } })).await?;
            }
            "setColorScheme" => browser.set_color_scheme(&text(first)?).await?,
            "colorScheme" => return to_json(browser.color_scheme().await?),
            other => return Err(PluginError::unsupported(other)),
        }
        to_json(&())
    }

    async fn close(&self, window: &Window) -> Result<()> {
        let Some(browser) = window.browser.lock().await.take() else { return Ok(()) };
        let _ = browser.end_film(None).await;
        match Arc::try_unwrap(browser) {
            Ok(browser) if window.options.keep_data => {
                self.left.lock().await.push((window.options.viewport.clone(), browser));
                Ok(())
            }
            Ok(browser) => browser.close().await,
            // Something is still going on in it.
            Err(browser) => browser.close().await,
        }
    }

    async fn shutdown(&self) {
        self.chromium.shutdown().await;
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    serve(Web::default()).await
}
