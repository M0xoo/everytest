//! The cookies of a session, which the engine knows as Chromium tells them.

use everytest_plugin_sdk::{Json, Result, from_json, to_json};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};

use crate::{Session, remote};

pub async fn act(session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
    #[derive(Deserialize)]
    struct New {
        cookie: Value,
    }
    #[derive(Deserialize)]
    struct Stored {
        cookies: Vec<Value>,
    }
    let bidi = &session.browser.bidi;
    let partition = json!({ "type": "storageKey", "userContext": session.user });
    if action == "cookies" {
        let stored: Stored = bidi.request("storage.getCookies", json!({ "partition": partition })).await?;
        return to_json(&stored.cookies.iter().map(told).collect::<Vec<_>>());
    }
    let cookie = wanted(&from_json::<New>(params)?.cookie);
    to_json(&bidi.send("storage.setCookie", json!({ "cookie": cookie, "partition": partition })).await.map(drop)?)
}

fn told(cookie: &Value) -> Value {
    let policy = match cookie["sameSite"].as_str() {
        Some("strict") => Some("Strict"),
        Some("lax") => Some("Lax"),
        Some("none") => Some("None"),
        _ => None,
    };
    let mut told = json!({
        "name": cookie["name"], "value": remote::text(&cookie["value"]), "domain": cookie["domain"], "path": cookie["path"],
        "expires": cookie["expiry"].as_f64().unwrap_or(-1.0), "httpOnly": cookie["httpOnly"], "secure": cookie["secure"],
        "session": cookie["expiry"].is_null(),
    });
    if let Some(policy) = policy {
        told["sameSite"] = policy.into();
    }
    told
}

fn wanted(cookie: &Value) -> Value {
    let url = cookie["url"].as_str().and_then(|url| Url::parse(url).ok());
    let folder = |url: &Url| url.path().rsplit_once('/').map_or("/", |(folder, _)| folder).to_owned() + "/";
    let mut wanted = json!({
        "name": cookie["name"], "value": { "type": "string", "value": cookie["value"] },
        "domain": cookie["domain"].as_str().or(url.as_ref().and_then(Url::host_str)),
        "path": cookie["path"].as_str().map(str::to_owned).or(url.as_ref().map(folder)).unwrap_or("/".to_owned()),
        "httpOnly": cookie["httpOnly"] == true,
        "secure": cookie["secure"].as_bool().unwrap_or(url.is_some_and(|url| url.scheme() == "https")),
    });
    if let Some(policy) = cookie["sameSite"].as_str() {
        wanted["sameSite"] = policy.to_lowercase().into();
    }
    if let Some(expires) = cookie["expires"].as_f64().filter(|expires| *expires >= 0.0) {
        wanted["expiry"] = (expires as u64).into();
    }
    wanted
}
