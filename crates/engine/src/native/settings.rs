//! Options of a browser context that change what its pages see of the world, as the browser plugin takes them.

use serde_json::{Map, Value as Json, json};

use super::value::{Fields, Value};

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
pub const MISSING: &[&str] = &["clientCertificates", "proxy"];

const MEDIA_FEATURES: &[(&str, &str)] = &[
    ("colorScheme", "prefers-color-scheme"),
    ("reducedMotion", "prefers-reduced-motion"),
    ("forcedColors", "forced-colors"),
    ("contrast", "prefers-contrast"),
];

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
