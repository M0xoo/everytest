//! What a page sees of the world around it: its screen, language, place, permissions and connection.

use everytest_plugin_sdk::{PluginError, Result};
use everytest_web::params::{Media, Settings, Topic};
use serde_json::{Value, json};

use crate::{cdp::ContextId, page::Page};

impl Page {
    pub async fn apply(&self, settings: &Settings, context: &ContextId) -> Result<()> {
        let mut sent = Vec::new();
        if let Some(viewport) = &settings.viewport {
            self.set_screen(settings.device_scale_factor.unwrap_or(1.0), settings.is_mobile);
            self.set_viewport(viewport, settings.screen.as_ref()).await?;
        }
        if settings.has_touch {
            self.set_touched();
            sent.push(self.tab.send_to_all("Emulation.setTouchEmulationEnabled", json!({ "enabled": true })));
        }
        if settings.user_agent.is_some() || settings.locale.is_some() {
            let agent = match &settings.user_agent {
                Some(agent) => agent.clone(),
                None => self.user_agent().await?,
            };
            let details = settings.user_agent.as_deref().map(|agent| describe_agent(agent, settings.is_mobile));
            let agent = json!({ "userAgent": agent, "acceptLanguage": settings.locale, "userAgentMetadata": details });
            sent.push(self.tab.send_to_all("Emulation.setUserAgentOverride", without_nulls(agent)));
        }
        if let Some(timezone) = &settings.timezone_id {
            self.tab
                .send_to_all("Emulation.setTimezoneOverride", json!({ "timezoneId": timezone }))
                .await
                .map_err(|_| PluginError::invalid(format!("unknown time zone `{timezone}`")))?;
        }
        if let Some(locale) = &settings.locale {
            match self.tab.send_to_all("Emulation.setLocaleOverride", json!({ "locale": locale })).await {
                // Another tab of the same process has already set it.
                Err(error) if !error.message.contains("Another locale override") => return Err(error),
                _ => {}
            }
        }
        if let Some(Media { r#type, features }) = &settings.media {
            let features: Vec<_> = features.iter().map(|(name, value)| json!({ "name": name, "value": value })).collect();
            let media = json!({ "media": r#type.as_deref().unwrap_or_default(), "features": features });
            sent.push(self.tab.send_to_all("Emulation.setEmulatedMedia", media));
        }
        if let Some(place) = &settings.geolocation {
            sent.push(self.tab.send_to_all("Emulation.setGeolocationOverride", json!(place)));
        }
        if settings.bypass_csp {
            sent.push(self.tab.send_to_all("Page.setBypassCSP", json!({ "enabled": true })));
        }
        if settings.ignore_https_errors {
            sent.push(self.tab.send_to_all("Security.setIgnoreCertificateErrors", json!({ "ignore": true })));
        }
        if settings.java_script_disabled {
            sent.push(self.tab.send_to_all("Emulation.setScriptExecutionDisabled", json!({ "value": true })));
        }
        if let Some(offline) = settings.offline {
            self.watch(Topic::Network).await?;
            let unlimited = json!({ "offline": offline, "latency": 0, "downloadThroughput": -1, "uploadThroughput": -1 });
            sent.push(self.tab.send_to_all("Network.emulateNetworkConditions", unlimited));
        }
        for reply in sent {
            reply.await?;
        }
        if let Some(names) = &settings.permissions {
            self.grant(names, settings.origin.as_deref(), context).await?;
        }
        if let Some(credentials) = &settings.http_credentials {
            self.sign_in_with(credentials.clone()).await?;
        }
        Ok(())
    }

    async fn grant(&self, names: &[String], origin: Option<&str>, context: &ContextId) -> Result<()> {
        if names.is_empty() {
            return self.browser("Browser.resetPermissions", context.of(json!({}))).await;
        }
        let known = |name: &String| {
            PERMISSIONS
                .iter()
                .find(|(ours, _)| ours == name)
                .map(|(_, theirs)| *theirs)
                .ok_or_else(|| PluginError::invalid(format!("unknown permission `{name}`")))
        };
        let permissions = names.iter().map(known).collect::<Result<Vec<_>>>()?;
        let grant = context.of(json!({ "permissions": permissions, "origin": origin }));
        self.browser("Browser.grantPermissions", without_nulls(grant)).await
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
