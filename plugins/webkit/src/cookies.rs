//! The cookies of a session, which the engine knows as Chromium tells them.

use everytest_plugin_sdk::{Json, PluginError, Result, from_json, to_json};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, value::RawValue};

use crate::{Session, host::Ask};

/// A cookie as libsoup keeps it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    /// In seconds since 1970, or -1 when it goes with the session.
    pub expires: i64,
    pub http_only: bool,
    pub secure: bool,
    pub same_site: String,
}

pub async fn act(session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
    #[derive(Deserialize)]
    struct New {
        cookie: Value,
    }
    if action == "cookies" {
        let told = session.browser.cookies().await?;
        let told = told.iter().map(|cookie| {
            let mut told = json!(cookie);
            told["session"] = (cookie.expires < 0).into();
            told
        });
        return to_json(&told.collect::<Vec<_>>());
    }
    let cookie = wanted(&from_json::<New>(params)?.cookie)?;
    session.browser.ask(&Ask::AddCookie { cookie }).await?;
    // It is there once they are told again.
    to_json(&session.browser.cookies().await.map(drop)?)
}

fn wanted(cookie: &Value) -> Result<Cookie> {
    let text = |name: &str| cookie[name].as_str().map(str::to_owned);
    let (scheme, rest) = cookie["url"].as_str().and_then(|url| url.split_once("://")).unzip();
    let (place, path) = rest.map(|rest| rest.split_once('/').unwrap_or((rest, ""))).unzip();
    let host =
        place.map(|place| place.rsplit_once('@').map_or(place, |(_, host)| host)).map(|host| match host.rsplit_once(':') {
            Some((host, port)) if port.bytes().all(|digit| digit.is_ascii_digit()) => host.to_owned(),
            _ => host.to_owned(),
        });
    let folder = path.map(|path| path.split(['?', '#']).next().unwrap_or_default());
    let folder = folder.map(|path| path.rsplit_once('/').map_or("/".to_owned(), |(folder, _)| format!("/{folder}/")));
    Ok(Cookie {
        name: text("name").unwrap_or_default(),
        value: text("value").unwrap_or_default(),
        domain: text("domain").or(host).ok_or_else(|| PluginError::invalid("the cookie has no url and no domain"))?,
        path: text("path").or(folder).unwrap_or("/".to_owned()),
        expires: cookie["expires"].as_f64().filter(|expires| *expires >= 0.0).map_or(-1, |expires| expires as i64),
        http_only: cookie["httpOnly"] == true,
        secure: cookie["secure"].as_bool().unwrap_or(scheme == Some("https")),
        same_site: text("sameSite").unwrap_or("Lax".to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_says_where_a_cookie_belongs() {
        let cookie = wanted(&json!({ "name": "a", "value": "b", "url": "https://x.test:8443/one/two?three/four" })).unwrap();
        assert_eq!((&*cookie.domain, &*cookie.path, cookie.secure, cookie.expires), ("x.test", "/one/", true, -1));
        let cookie = wanted(&json!({ "name": "a", "value": "b", "url": "http://x.test" })).unwrap();
        assert_eq!((&*cookie.path, cookie.secure), ("/", false));
        assert!(wanted(&json!({ "name": "a", "value": "b" })).is_err());
    }
}
