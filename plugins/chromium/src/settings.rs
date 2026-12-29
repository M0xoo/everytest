//! What a page sees of the world around it: its screen, language, place, permissions and connection.

use std::collections::BTreeMap;

use everytest_plugin_sdk::{PluginError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{cdp::ContextId, network::Topic, page::Page};

/// Pages are told that all went well, as Playwright does.
const NO_SERVICE_WORKERS: &str = "if (self.ServiceWorkerContainer) ServiceWorkerContainer.prototype.register = async () => {
  console.warn('Service Worker registration blocked by EveryTest');
};";

#[derive(Clone, Copy, PartialEq, Deserialize)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, PartialEq, Deserialize)]
pub struct Media {
    /// `screen` or `print`; as it is when missing.
    r#type: Option<String>,
    /// Media features such as `prefers-color-scheme`. An empty value takes the override away.
    #[serde(default)]
    features: BTreeMap<String, String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    accuracy: f64,
}

#[derive(Clone, PartialEq, Deserialize)]
pub struct Credentials {
    pub username: String,
    pub password: String,
    /// The only origin that gets them.
    pub origin: Option<String>,
}

/// Everything is as the browser has it, except what is given.
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Settings {
    viewport: Option<Viewport>,
    screen: Option<Viewport>,
    device_scale_factor: Option<f64>,
    is_mobile: bool,
    has_touch: bool,
    user_agent: Option<String>,
    locale: Option<String>,
    timezone_id: Option<String>,
    media: Option<Media>,
    geolocation: Option<Place>,
    /// Replaces what was granted before; for `origin` alone when given.
    permissions: Option<Vec<String>>,
    origin: Option<String>,
    http_credentials: Option<Credentials>,
    /// The test asks when the network is quiet, which takes all requests of a document to tell.
    follows_requests: bool,
    #[serde(rename = "bypassCSP")]
    bypass_csp: bool,
    #[serde(rename = "ignoreHTTPSErrors")]
    ignore_https_errors: bool,
    java_script_disabled: bool,
    offline: Option<bool>,
    /// `allow` or `block`.
    service_workers: Option<String>,
}

impl Settings {
    pub async fn apply(&self, page: &Page, context: &ContextId) -> Result<()> {
        let mut sent = Vec::new();
        if let Some(viewport) = &self.viewport {
            page.set_screen(self.device_scale_factor.unwrap_or(1.0), self.is_mobile);
            sent.push(page.set_viewport(viewport, self.screen.as_ref()));
        }
        if self.has_touch {
            page.set_touched();
            sent.push(page.tab.send_to_all("Emulation.setTouchEmulationEnabled", json!({ "enabled": true })));
        }
        if self.user_agent.is_some() || self.locale.is_some() {
            let agent = match &self.user_agent {
                Some(agent) => agent.clone(),
                None => page.user_agent().await?,
            };
            let details = self.user_agent.as_deref().map(|agent| describe_agent(agent, self.is_mobile));
            let agent = json!({ "userAgent": agent, "acceptLanguage": self.locale, "userAgentMetadata": details });
            sent.push(page.tab.send_to_all("Emulation.setUserAgentOverride", without_nulls(agent)));
        }
        let timezone = self
            .timezone_id
            .as_ref()
            .map(|timezone| (timezone, page.tab.send_to_all("Emulation.setTimezoneOverride", json!({ "timezoneId": timezone }))));
        let locale =
            self.locale.as_ref().map(|locale| page.tab.send_to_all("Emulation.setLocaleOverride", json!({ "locale": locale })));
        if let Some(Media { r#type, features }) = &self.media {
            let features: Vec<_> = features.iter().map(|(name, value)| json!({ "name": name, "value": value })).collect();
            let media = json!({ "media": r#type.as_deref().unwrap_or_default(), "features": features });
            sent.push(page.tab.send_to_all("Emulation.setEmulatedMedia", media));
        }
        if let Some(place) = &self.geolocation {
            sent.push(page.tab.send_to_all("Emulation.setGeolocationOverride", json!(place)));
        }
        if self.bypass_csp {
            sent.push(page.tab.send_to_all("Page.setBypassCSP", json!({ "enabled": true })));
        }
        if self.ignore_https_errors {
            sent.push(page.tab.send_to_all("Security.setIgnoreCertificateErrors", json!({ "ignore": true })));
        }
        if self.java_script_disabled {
            sent.push(page.tab.send_to_all("Emulation.setScriptExecutionDisabled", json!({ "value": true })));
        }
        if self.follows_requests {
            page.tab.follow_requests().await?;
        }
        if self.service_workers.as_deref() == Some("block") {
            sent.push(page.tab.add_to_all("Page.addScriptToEvaluateOnNewDocument", json!({ "source": NO_SERVICE_WORKERS })));
        }
        if let Some(offline) = self.offline {
            page.watch(Topic::Network).await?;
            let unlimited = json!({ "offline": offline, "latency": 0, "downloadThroughput": -1, "uploadThroughput": -1 });
            sent.push(page.tab.send_to_all("Network.emulateNetworkConditions", unlimited));
        }
        if let Some((timezone, reply)) = timezone {
            reply.await.map_err(|_| PluginError::invalid(format!("unknown time zone `{timezone}`")))?;
        }
        if let Some(reply) = locale {
            match reply.await {
                // Another tab of the same process has already set it.
                Err(error) if !error.message.contains("Another locale override") => return Err(error),
                _ => {}
            }
        }
        for reply in sent {
            reply.await?;
        }
        if let Some(names) = &self.permissions {
            self.grant(names, page, context).await?;
        }
        if let Some(credentials) = &self.http_credentials {
            page.sign_in_with(credentials.clone()).await?;
        }
        Ok(())
    }

    async fn grant(&self, names: &[String], page: &Page, context: &ContextId) -> Result<()> {
        if names.is_empty() {
            return page.browser("Browser.resetPermissions", context.of(json!({}))).await;
        }
        let known = |name: &String| {
            PERMISSIONS
                .iter()
                .find(|(ours, _)| ours == name)
                .map(|(_, theirs)| *theirs)
                .ok_or_else(|| PluginError::invalid(format!("unknown permission `{name}`")))
        };
        let permissions = names.iter().map(known).collect::<Result<Vec<_>>>()?;
        let grant = context.of(json!({ "permissions": permissions, "origin": self.origin }));
        page.browser("Browser.grantPermissions", without_nulls(grant)).await
    }
}

fn without_nulls(mut value: Value) -> Value {
    if let Value::Object(fields) = &mut value {
        fields.retain(|_, value| !value.is_null());
    }
    value
}

const PERMISSIONS: &[(&str, &str)] = &[
    ("accelerometer", "sensors"),
    ("ambient-light-sensor", "sensors"),
    ("background-sync", "backgroundSync"),
    ("camera", "videoCapture"),
    ("clipboard-read", "clipboardReadWrite"),
    ("clipboard-write", "clipboardSanitizedWrite"),
    ("geolocation", "geolocation"),
    ("gyroscope", "sensors"),
    ("local-fonts", "localFonts"),
    ("local-network-access", "localNetworkAccess"),
    ("magnetometer", "sensors"),
    ("microphone", "audioCapture"),
    ("midi", "midi"),
    ("midi-sysex", "midiSysex"),
    ("notifications", "notifications"),
    ("payment-handler", "paymentHandler"),
    ("storage-access", "storageAccess"),
];

/// What a browser with this user agent says when a page asks for its parts.
fn describe_agent(agent: &str, is_mobile: bool) -> Value {
    const SYSTEMS: &[(&str, &str)] = &[
        ("Android ", "Android"),
        ("iPhone OS ", "iOS"),
        ("iPad; CPU OS ", "iOS"),
        ("Mac OS X ", "macOS"),
        ("Windows ", "Windows"),
    ];
    let found = SYSTEMS.iter().find_map(|(mark, name)| Some((*name, agent.split_once(mark)?.1)));
    let (platform, version) = match found {
        Some((name, rest)) => {
            let rest = rest.trim_start_matches(|character: char| !character.is_ascii_digit());
            let end =
                rest.find(|character: char| !(character.is_ascii_digit() || "._".contains(character))).unwrap_or(rest.len());
            (name, &rest[..end])
        }
        None if agent.to_lowercase().contains("linux") => ("Linux", ""),
        None => ("", ""),
    };
    let architecture = if agent.contains("ARM") || matches!(platform, "Android" | "iOS") { "arm" } else { "x86" };
    json!({
        "mobile": is_mobile, "model": "", "platform": platform, "platformVersion": version, "architecture": architecture,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cdp::Cdp;

    #[tokio::test]
    async fn settings_do_not_wait_for_each_other() {
        let (cdp, mut commands) = Cdp::new();
        let page = Page::waiting(&cdp, "tab".to_owned(), "session".to_owned());
        page.tab.let_go();
        while commands.try_recv().is_ok() {}

        let settings: Settings = serde_json::from_value(json!({
            "viewport": { "width": 800, "height": 600 }, "hasTouch": true, "userAgent": "Some browser",
            "timezoneId": "Europe/Paris", "locale": "fr-FR", "media": { "type": "print" },
        }))
        .unwrap();
        let context = ContextId::default();
        tokio::select! {
            biased;
            _ = settings.apply(&page, &context) => panic!("nothing has answered yet"),
            () = std::future::ready(()) => {}
        }

        let mut sent = Vec::new();
        while let Ok(command) = commands.try_recv() {
            let command: Value = serde_json::from_slice(&command).unwrap();
            sent.push(command["method"].as_str().unwrap().to_owned());
        }
        let expected = [
            "Emulation.setDeviceMetricsOverride",
            "Emulation.setTouchEmulationEnabled",
            "Emulation.setUserAgentOverride",
            "Emulation.setTimezoneOverride",
            "Emulation.setLocaleOverride",
            "Emulation.setEmulatedMedia",
        ];
        assert_eq!(sent, expected);
    }
}
