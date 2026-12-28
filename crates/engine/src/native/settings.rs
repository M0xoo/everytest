//! Options of a browser context that change what its pages see of the world, as the browser plugin takes them.

use serde_json::{Map, Value as Json, json};

use super::value::{Fields, Flow, Stop, Value};

/// Options the plugin takes as they are.
const SETTINGS: &[&str] = &[
    "viewport",
    "screen",
    "deviceScaleFactor",
    "isMobile",
    "hasTouch",
    "userAgent",
    "locale",
    "timezoneId",
    "geolocation",
    "permissions",
    "bypassCSP",
    "ignoreHTTPSErrors",
    "offline",
];

/// Options nothing here can do yet.
pub const MISSING: &[&str] = &["clientCertificates"];

const MEDIA_FEATURES: &[(&str, &str)] = &[
    ("colorScheme", "prefers-color-scheme"),
    ("reducedMotion", "prefers-reduced-motion"),
    ("forcedColors", "forced-colors"),
    ("contrast", "prefers-contrast"),
];

/// Which browser the options ask for, and how it is started. Nothing if it is the usual one.
pub fn launch(option: impl Fn(&str) -> Value) -> Flow<Option<Json>> {
    /// What changes nothing about the browser, or is seen to elsewhere.
    const HARMLESS: &[&str] = &[
        "args",
        "artifactsDir",
        "channel",
        "devtools",
        "downloadsPath",
        "env",
        "executablePath",
        "firefoxUserPrefs",
        "handleSIGHUP",
        "handleSIGINT",
        "handleSIGTERM",
        "headless",
        "ignoreDefaultArgs",
        "logger",
        "proxy",
        "slowMo",
        "timeout",
        "tracesDir",
    ];
    let options = option("launchOptions");
    if let Value::Object(given) = &options {
        let given = given.fields.borrow();
        if let Some((name, _)) = given.iter().find(|(name, value)| !HARMLESS.contains(&&***name) && !value.is_nothing()) {
            return Err(Stop::gap(format_args!("the option \"launchOptions.{name}\"")));
        }
    }
    let either = |name: &str| Some(options.field(name)).filter(|value| !value.is_nothing()).unwrap_or_else(|| option(name));
    let mut launch = Map::new();
    for (name, value) in [
        ("channel", either("channel")),
        ("executable", options.field("executablePath")),
        ("args", options.field("args")),
        ("proxy", proxy(&options.field("proxy"))),
        ("env", options.field("env")),
        ("ignored", options.field("ignoreDefaultArgs")),
    ] {
        let is_empty = matches!(&value, Value::List(items) if items.borrow().is_empty());
        if let Some(value) = value.to_json().filter(|_| !value.is_nothing() && !is_empty) {
            launch.insert(name.to_owned(), value);
        }
    }
    let headless = either("headless");
    if !headless.is_nothing() && !headless.is_true() {
        launch.insert("headed".to_owned(), true.into());
    }
    Ok((!launch.is_empty()).then(|| launch.into()))
}

/// The server that requests go through, or nothing.
pub fn proxy(given: &Value) -> Value {
    let server = given.field("server").to_text();
    if given.is_nothing() || server.is_empty() || server == "per-context" {
        return Value::Undefined;
    }
    let server = if server.contains("://") { server } else { format!("http://{server}") };
    let given = ["bypass", "username", "password"].map(|name| (name.into(), given.field(name)));
    Value::object(
        [("server".into(), server.into())]
            .into_iter()
            .chain(given.into_iter().filter(|(_, value)| !value.is_nothing()))
            .collect(),
    )
}

pub fn from_options(options: &Fields) -> Json {
    let given = |name: &&str| Some(((*name).to_owned(), options.get(*name).filter(|value| !value.is_nothing())?.to_json()?));
    let mut settings: Map<_, _> = SETTINGS.iter().filter_map(given).collect();
    if options.get("javaScriptEnabled").is_some_and(|enabled| !enabled.is_true() && !enabled.is_nothing()) {
        settings.insert("javaScriptDisabled".to_owned(), true.into());
    }
    if let Some(known) = options.get("httpCredentials").filter(|known| !known.is_nothing()) {
        settings.insert("httpCredentials".to_owned(), credentials(known));
    }
    let media = media(options);
    if media["features"] != json!({}) {
        settings.insert("media".to_owned(), media);
    }
    settings.into()
}

pub fn credentials(known: &Value) -> Json {
    let [username, password, origin] = ["username", "password", "origin"].map(|name| known.field(name).to_json());
    json!({ "username": username, "password": password, "origin": origin })
}

/// How pages are shown, with an empty value where an override is taken away.
pub fn media(options: &Fields) -> Json {
    let features = MEDIA_FEATURES.iter().filter_map(|(name, feature)| {
        let value = options.get(*name).filter(|value| !matches!(value, Value::Undefined))?;
        let value = value.as_text().filter(|value| ***value != *"no-override").map_or(String::new(), ToString::to_string);
        Some(((*feature).to_owned(), value.into()))
    });
    let kind = options.get("media").and_then(Value::as_text);
    json!({ "type": kind.map(|kind| &**kind), "features": features.collect::<Map<_, _>>() })
}
