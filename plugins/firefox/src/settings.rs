//! What a page sees of the world around it: its screen, language, place, permissions and connection.

use std::sync::atomic::Ordering;

use everytest_plugin_sdk::{PluginError, Result};
use everytest_web::{
    NO_SERVICE_WORKERS,
    params::{Media, Settings, Viewport},
};
use serde_json::{Map, Value, json};

use crate::page::Page;

/// The preferences that say what happens when a page asks for something.
const PERMISSIONS: &[(&str, &str)] = &[
    ("camera", "permissions.default.camera"),
    ("geolocation", "permissions.default.geo"),
    ("microphone", "permissions.default.microphone"),
    ("notifications", "permissions.default.desktop-notification"),
];
/// Pages may do these without asking.
const GRANTED: &[&str] = &["clipboard-read", "clipboard-write"];

const COLOR_SCHEME: &str = "prefers-color-scheme";
/// What the browser calls the other media features, for which the protocol has no words.
const FEATURES: &[(&str, &str)] = &[
    ("forced-colors", "forcedColorsOverride"),
    ("prefers-contrast", "prefersContrastOverride"),
    ("prefers-reduced-motion", "prefersReducedMotionOverride"),
];

const GRANT: &str = "(_, [all, granted]) => {
    for (const name of all) {
        if (granted.includes(name)) Services.prefs.setIntPref(name, 1);
        else Services.prefs.clearUserPref(name);
    }
}";

/// Makes the browser's window as large as the page in it, which else hears nothing of the mouse beyond the window's edge.
/// The keyboard is for the page, too, and not for the address bar.
const MAKE_ROOM: &str = "({ embedderElement: page }) => {
    const { right, bottom } = page.getBoundingClientRect();
    const window = page.ownerDocument.defaultView;
    const [wider, higher] = [Math.ceil(right) - window.innerWidth, Math.ceil(bottom) - window.innerHeight];
    if (wider > 0 || higher > 0) window.everytest ??= [window.outerWidth, window.outerHeight];
    if (wider > 0 || higher > 0) window.resizeBy(Math.max(wider, 0), Math.max(higher, 0));
    page.focus();
}";

/// Waits until the window shows the page, as input goes to the one that is shown, and gives it the size back that it had
/// before the pages of other tests. The mouse that one of them left over the window is gone.
pub const AS_IT_WAS: &str = "async ({ embedderElement: page }) => {
    const window = page.ownerDocument.defaultView;
    if (window.gBrowser._switcher?.switchInProgress) {
        await new Promise((shown) => window.addEventListener('TabSwitched', shown, { once: true }));
    }
    if (window.everytest) window.resizeTo(...window.everytest);
    delete window.everytest;
    window.synthesizeMouseEvent('mousecancel', 0, 0, {}, {});
}";

impl Page {
    /// Applies `settings` to this page, or to all pages of the user context `user`, also those to come.
    pub async fn apply(&self, settings: &Settings, user: Option<&str>) -> Result<()> {
        let of = |mut asked: Value| {
            match user {
                Some(user) => asked["userContexts"] = json!([user]),
                None => asked["contexts"] = json!([self.tab.root]),
            }
            asked
        };
        let bidi = &self.tab.bidi;
        let mut sent = Vec::new();
        if let Some(viewport) = settings.viewport {
            let dots = settings.device_scale_factor.unwrap_or(1.0);
            *self.dots.lock().unwrap() = dots;
            *self.viewport.lock().unwrap() = Some(viewport);
            let mut size = json!({ "viewport": size_of(viewport), "devicePixelRatio": dots });
            match user {
                Some(user) => size["userContexts"] = json!([user]),
                None => size["context"] = self.tab.root.as_str().into(),
            }
            sent.push(bidi.send("browsingContext.setViewport", size));
            let screen = json!({ "screenArea": size_of(settings.screen.unwrap_or(viewport)) });
            sent.push(bidi.send("emulation.setScreenSettingsOverride", of(screen)));
        }
        if let Some(agent) = &settings.user_agent {
            sent.push(bidi.send("emulation.setUserAgentOverride", of(json!({ "userAgent": agent }))));
        }
        if let Some(locale) = &settings.locale {
            sent.push(bidi.send("emulation.setLocaleOverride", of(json!({ "locale": locale }))));
        }
        if let Some(timezone) = &settings.timezone_id {
            let unknown = |_| PluginError::invalid(format!("unknown time zone `{timezone}`"));
            bidi.send("emulation.setTimezoneOverride", of(json!({ "timezone": timezone }))).await.map_err(unknown)?;
        }
        if let Some(scheme) = settings.media.as_ref().and_then(|media| media.features.get(COLOR_SCHEME)) {
            let features = json!({ COLOR_SCHEME: Some(scheme).filter(|scheme| !scheme.is_empty()) });
            sent.push(bidi.send("emulation.setMediaFeaturesOverride", of(json!({ "features": features }))));
        }
        if let Some(place) = &settings.geolocation {
            sent.push(bidi.send("emulation.setGeolocationOverride", of(json!({ "coordinates": place }))));
        }
        if let Some(offline) = settings.offline {
            let conditions = if offline { json!({ "type": "offline" }) } else { Value::Null };
            sent.push(bidi.send("emulation.setNetworkConditions", of(json!({ "networkConditions": conditions }))));
        }
        if settings.service_workers.as_deref() == Some("block") {
            let script = json!({ "functionDeclaration": format!("() => {{ {NO_SERVICE_WORKERS} }}") });
            sent.push(bidi.send("script.addPreloadScript", of(script)));
        }
        for reply in sent {
            reply.await?;
        }
        if settings.viewport.is_some() {
            self.make_room().await?;
        }
        if let Some(media) = &settings.media {
            let is_known = |name: &str| name == COLOR_SCHEME || FEATURES.iter().any(|(known, _)| *known == name);
            if let Some(unknown) = media.features.keys().find(|name| !is_known(name)) {
                return Err(PluginError::invalid(format!("Firefox cannot change {unknown}")));
            }
            let forced = forced(media);
            if forced != std::mem::replace(&mut *self.forced.lock().unwrap(), forced.clone()) {
                self.chrome("(page, forced) => { Object.assign(page, forced); }", &json!(forced)).await?;
            }
        }
        if settings.has_touch {
            self.chrome("(page) => { page.touchEventsOverride = 'enabled'; }", &Value::Null).await?;
        }
        if settings.java_script_disabled {
            self.chrome("(page) => { page.allowJavascript = false; }", &Value::Null).await?;
            self.java_script_disabled.store(true, Ordering::Relaxed);
            // The document that is there still hides what is for pages without scripts.
            self.send("browsingContext.navigate", json!({ "url": "about:blank", "wait": "complete" })).await?;
        }
        if settings.bypass_csp {
            return Err(PluginError::unsupported("bypassCSP"));
        }
        if let Some(names) = &settings.permissions {
            self.grant(names).await?;
        }
        if let Some(credentials) = &settings.http_credentials {
            self.sign_in_with(credentials.clone());
        }
        Ok(())
    }

    /// The whole browser belongs to the session, so what it is allowed holds for every page and origin.
    pub async fn grant(&self, names: &[String]) -> Result<()> {
        let mut granted = Vec::new();
        for name in names.iter().filter(|name| !GRANTED.contains(&name.as_str())) {
            let known = PERMISSIONS.iter().find(|(ours, _)| ours == name);
            granted.push(known.ok_or_else(|| PluginError::invalid(format!("Unknown permission: {name}")))?.1);
        }
        let all: Vec<_> = PERMISSIONS.iter().map(|(_, preference)| *preference).collect();
        self.chrome(GRANT, &json!([all, granted])).await.map(drop)
    }

    pub async fn set_viewport(&self, viewport: Viewport) -> Result<()> {
        *self.viewport.lock().unwrap() = Some(viewport);
        self.send("browsingContext.setViewport", json!({ "viewport": size_of(viewport) })).await?;
        self.make_room().await
    }

    pub async fn make_room(&self) -> Result<()> {
        self.chrome(MAKE_ROOM, &Value::Null).await.map(drop)
    }
}

/// What the browser makes a page believe of the media it is shown on.
pub fn forced(media: &Media) -> Map<String, Value> {
    let value = |name: &str| media.features.get(name).filter(|value| !value.is_empty()).map_or("none", String::as_str);
    let mut forced: Map<_, _> = FEATURES.iter().map(|(name, ours)| ((*ours).to_owned(), value(name).into())).collect();
    forced.insert("mediumOverride".to_owned(), media.r#type.as_deref().unwrap_or_default().into());
    forced
}

fn size_of(viewport: Viewport) -> Value {
    json!({ "width": viewport.width, "height": viewport.height })
}
