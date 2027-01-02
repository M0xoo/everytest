//! What a page sees of the world around it: its screen, language, place, permissions and connection.

use std::collections::BTreeMap;

use everytest_plugin_sdk::{PluginError, Result};
use everytest_web::{
    NO_SERVICE_WORKERS,
    params::{Settings, Viewport},
};
use serde_json::json;

use crate::{host::Ask, page::Page};

/// What a page may be granted, and what it may do without asking.
const PERMISSIONS: &[&str] = &["clipboard-read", "clipboard-write", "geolocation", "notifications"];
/// A word of pages, and what the inspector calls it.
type Word = (&'static str, &'static str);

/// The media features that the inspector changes, and what it calls their values.
const FEATURES: &[(&str, &str, &[Word])] = &[
    ("prefers-color-scheme", "PrefersColorScheme", &[("light", "Light"), ("dark", "Dark")]),
    ("prefers-contrast", "PrefersContrast", &[("more", "More"), ("no-preference", "NoPreference")]),
    ("prefers-reduced-motion", "PrefersReducedMotion", &[("reduce", "Reduce"), ("no-preference", "NoPreference")]),
];
/// WebKitGTK tells pages of fingers, but says that there are none where the screen takes none.
const TOUCH: &str = "{
    Object.defineProperty(Navigator.prototype, 'maxTouchPoints', { configurable: true, get: () => 1 });
    for (const of of [Window.prototype, Document.prototype, HTMLElement.prototype]) {
        for (const kind of ['touchstart', 'touchmove', 'touchend', 'touchcancel']) {
            const set = new WeakMap();
            Object.defineProperty(of, `on${kind}`, {
                configurable: true, enumerable: true,
                get() { return set.get(this ?? window) ?? null; },
                set(does) {
                    const to = this ?? window;
                    if (!set.has(to)) to.addEventListener(kind, (event) => {
                        if (set.get(to)?.call(to, event) === false) event.preventDefault();
                    }, { passive: false });
                    set.set(to, typeof does === 'function' ? does : null);
                },
            });
        }
    }
}";
/// The connection is cut where the page does not see it.
const OFFLINE: &str = "(isOffline) => {
    Object.defineProperty(Navigator.prototype, 'onLine', { configurable: true, get: () => !isOffline });
    dispatchEvent(new Event(isOffline ? 'offline' : 'online'));
}";

/// What holds for a whole process of WebKit from its start on.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Surroundings {
    pub zone: Option<String>,
    pub language: Option<String>,
    /// How many dots a pixel has.
    pub dots: u32,
}

impl Default for Surroundings {
    fn default() -> Self {
        Self { zone: None, language: None, dots: 1 }
    }
}

impl Surroundings {
    pub fn of(settings: &Settings) -> Result<Self> {
        let wanted = settings.device_scale_factor.unwrap_or(1.0);
        let dots = (1..=4).find(|dots| f64::from(*dots) == wanted);
        let dots = dots.ok_or_else(|| PluginError::invalid("WebKitGTK has only whole numbers as deviceScaleFactor"))?;
        if let Some(zone) = &settings.timezone_id
            && !std::path::Path::new("/usr/share/zoneinfo").join(zone).is_file()
        {
            return Err(PluginError::invalid(format!("unknown time zone `{zone}`")));
        }
        Ok(Self { zone: settings.timezone_id.clone(), language: settings.locale.clone(), dots })
    }
}

impl Page {
    /// Applies `settings`, but for what [`Surroundings`] has.
    pub async fn apply(&self, settings: &Settings) -> Result<()> {
        if settings.is_mobile {
            return Err(PluginError::unsupported("isMobile"));
        }
        if settings.bypass_csp {
            return Err(PluginError::unsupported("bypassCSP"));
        }
        let inspector = self.tab.inspector()?;
        let mut sent = Vec::new();
        if let Some(viewport) = settings.viewport {
            self.set_viewport(viewport).await?;
            let Viewport { width, height } = settings.screen.unwrap_or(viewport);
            sent.push(inspector.keep("Page.setScreenSizeOverride", json!({ "width": width, "height": height }), |_| true));
        }
        if let Some(agent) = &settings.user_agent {
            sent.push(inspector.keep("Page.overrideUserAgent", json!({ "value": agent }), |_| true));
        }
        if let Some(media) = &settings.media {
            sent.push(inspector.keep(
                "Page.setEmulatedMedia",
                json!({ "media": media.r#type.as_deref().unwrap_or_default() }),
                |_| true,
            ));
            for (name, asked) in preferences(&media.features)? {
                sent.push(inspector.keep("Page.overrideUserPreference", asked, move |known| known["name"] == name));
            }
        }
        if settings.has_touch {
            self.add_script(TOUCH.to_owned()).await?;
            self.run_now(TOUCH).await?;
        }
        if settings.java_script_disabled {
            self.ask(Ask::StopScripts { page: self.number }).await?;
        }
        for reply in sent {
            reply.await?;
        }
        if settings.service_workers.as_deref() == Some("block") {
            self.add_init_script(NO_SERVICE_WORKERS).await?;
        }
        if let Some(place) = &settings.geolocation {
            let (latitude, longitude, accuracy) = (place.latitude, place.longitude, place.accuracy);
            self.ask(Ask::SetPlace { latitude, longitude, accuracy }).await?;
        }
        if let Some(is_offline) = settings.offline {
            self.ask(Ask::SetOffline { is_offline }).await?;
            let source = format!("({OFFLINE})({is_offline})");
            self.add_script(source.clone()).await?;
            self.run_now(&source).await?;
        }
        if let Some(names) = &settings.permissions {
            if let Some(unknown) = names.iter().find(|name| !PERMISSIONS.contains(&name.as_str())) {
                return Err(PluginError::invalid(format!("Unknown permission: {unknown}")));
            }
            self.ask(Ask::Grant { permissions: names.clone() }).await?;
        }
        if let Some(credentials) = &settings.http_credentials {
            self.sign_in_with(credentials).await?;
        }
        Ok(())
    }

    pub async fn set_viewport(&self, viewport: Viewport) -> Result<()> {
        *self.viewport.lock().unwrap() = Some(viewport);
        let size = |length: u32| i32::try_from(length).unwrap_or(i32::MAX);
        self.ask(Ask::Resize { page: self.number, width: size(viewport.width), height: size(viewport.height) }).await?;
        // GTK gives it its size with the next picture.
        let is_there = "async (width, height) => {
            while (innerWidth !== width || innerHeight !== height) await new Promise((done) => setTimeout(done, 1));
        }";
        let size = vec![json!({ "value": viewport.width }), json!({ "value": viewport.height })];
        self.resized(is_there, size).await
    }
}

/// The changes of media features, by what the inspector calls each feature.
fn preferences(features: &BTreeMap<String, String>) -> Result<Vec<(&'static str, serde_json::Value)>> {
    let mut changes = Vec::new();
    for (feature, value) in features {
        // Those that are not there are as nobody would change them.
        if value.is_empty() || value == "none" {
            if let Some((_, name, _)) = FEATURES.iter().find(|(known, ..)| known == feature) {
                changes.push((*name, json!({ "name": name })));
            }
            continue;
        }
        let known = FEATURES.iter().find(|(known, ..)| known == feature);
        let change = known.and_then(|(_, name, values)| Some((*name, values.iter().find(|(ours, _)| ours == value)?.1)));
        let (name, theirs) = change.ok_or_else(|| PluginError::invalid(format!("WebKit cannot make {feature} {value}")))?;
        changes.push((name, json!({ "name": name, "value": theirs })));
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_features_have_the_names_of_the_inspector() {
        let of = |name: &str, value: &str| preferences(&BTreeMap::from([(name.to_owned(), value.to_owned())]));
        assert_eq!(of("prefers-color-scheme", "dark").unwrap()[0].1, json!({ "name": "PrefersColorScheme", "value": "Dark" }));
        assert_eq!(of("prefers-color-scheme", "").unwrap()[0].1, json!({ "name": "PrefersColorScheme" }));
        assert!(of("forced-colors", "none").unwrap().is_empty());
        assert!(of("forced-colors", "active").is_err());
    }
}
