//! Videos of pages: pictures from the browser as it draws them, encoded by the browser itself.

use std::{
    env, fs,
    path::Path,
    process,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_plugin_sdk::{PluginError, Result, from_json, to_json};
use everytest_web::params::{Call, LoadState};
use everytest_webm::{Part, file};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::time::Instant;

use crate::{
    cdp::{Cdp, Event},
    page::Page,
    prepare,
    tab::ACKNOWLEDGE,
};

const ENCODE: &str = include_str!("encode.js");
/// Pictures in a second, unless someone asks for more or less.
pub const SPEED: f64 = 25.0;
/// How long the last picture shows at least, in seconds.
const REST: f64 = 1.0;
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Clone)]
struct Picture {
    /// Seconds since 1970.
    at: f64,
    /// Base64, as it came.
    data: String,
}

/// What a page showed, from when it was asked for until the page is gone.
pub struct Film {
    pub width: u64,
    pub height: u64,
    /// The least seconds between two pictures.
    pause: f64,
    pictures: Mutex<Vec<Picture>>,
}

/// A picture as the browser tells of it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Told {
    data: String,
    metadata: Metadata,
    session_id: i64,
}

#[derive(Deserialize)]
struct Metadata {
    timestamp: Option<f64>,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

impl Film {
    pub fn new(width: u64, height: u64, speed: f64) -> Arc<Self> {
        // The encoder wants even numbers.
        Arc::new(Self { width: width.max(2) & !1, height: height.max(2) & !1, pause: 1.0 / speed, pictures: Mutex::default() })
    }

    /// Takes in a picture, and answers the command that asks for the next one.
    pub fn take(&self, event: &Event) -> Option<(&'static str, serde_json::Value)> {
        let Told { data, metadata, session_id } = event.parse().ok()?;
        let at = metadata.timestamp.unwrap_or_else(now);
        let mut pictures = self.pictures.lock().unwrap();
        match pictures.last_mut() {
            Some(last) if at - last.at < self.pause => last.data = data,
            _ => pictures.push(Picture { at, data }),
        }
        Some((ACKNOWLEDGE, json!({ "sessionId": session_id })))
    }

    /// Writes the video to `path`, and keeps the pictures if filming goes on. Answers when it begins, in seconds since 1970.
    pub async fn save(&self, cdp: &Arc<Cdp>, path: &Path, goes_on: bool) -> Result<f64> {
        #[derive(Serialize)]
        struct Frame<'a> {
            at: u64,
            picture: &'a str,
        }
        #[derive(Deserialize)]
        struct Encoded {
            at: u64,
            key: bool,
            data: String,
        }
        let pictures = {
            let mut pictures = self.pictures.lock().unwrap();
            if goes_on { pictures.clone() } else { std::mem::take(&mut *pictures) }
        };
        let Some(begin) = pictures.first().map(|picture| picture.at) else {
            return Err(PluginError::internal("the page was gone before it showed anything"));
        };
        let after = |at: f64| ((at - begin).max(0.0) * 1e6) as u64;
        let last = pictures.last().map_or(begin, |picture| picture.at);
        let mut frames: Vec<_> = pictures.iter().map(|picture| Frame { at: after(picture.at), picture: &picture.data }).collect();
        // Players stop at the last picture, so it comes again when the video ends.
        let end = after(now().min(last + 10.0).max(last + REST));
        if let Some(last) = pictures.last() {
            frames.push(Frame { at: end, picture: &last.data });
        }
        let argument = to_json(&json!({ "width": self.width, "height": self.height, "frames": frames }))?;

        let desk = prepare(Arc::clone(cdp), None).await?;
        let encoded = encode(&desk.page, &argument).await;
        drop(cdp.send(None, "Target.disposeBrowserContext", desk.context.of(json!({}))));
        let parts = encoded?.into_iter().map(|Encoded { at, key, data }| {
            let data = BASE64_STANDARD.decode(data).map_err(PluginError::internal)?;
            Ok(Part { at: at / 1000, is_key: key, data })
        });
        let video = file(self.width, self.height, &parts.collect::<Result<Vec<_>>>()?, end / 1000);
        let saved = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(path, video));
        return saved.map(|()| begin).map_err(|error| PluginError::internal(format!("cannot write {}: {error}", path.display())));

        async fn encode(page: &Page, argument: &serde_json::value::RawValue) -> Result<Vec<Encoded>> {
            let deadline = Instant::now() + PATIENCE;
            // Encoders are only there for pages the browser trusts, such as files.
            let place = env::temp_dir().join(format!("everytest-{}-encoder.html", process::id()));
            fs::write(&place, "<!doctype html>").map_err(PluginError::internal)?;
            page.goto(&page.root(), &format!("file://{}", place.display()), None, LoadState::Load, deadline).await?;
            let call = Call { function: ENCODE.to_owned(), argument, handles: Vec::new(), keep: false };
            from_json(Some(&*page.evaluate(&page.root(), &call, deadline).await?))
        }
    }
}

impl Page {
    /// Adds what the page shows last, as it may close before the browser sends that.
    pub async fn complete(&self, film: &Film) {
        if let Ok(data) = self.glance().await {
            film.pictures.lock().unwrap().push(Picture { at: now(), data });
        }
    }

    /// The window as it is right now, as a JPEG in base64. Nothing in the page is changed for it.
    pub async fn glance(&self) -> Result<String> {
        #[derive(Deserialize)]
        struct Taken {
            data: String,
        }
        let taken = self.send("Page.captureScreenshot", json!({ "format": "jpeg", "quality": 90 })).await?;
        Ok(from_json::<Taken>(Some(&*taken))?.data)
    }

    /// Has the browser send pictures of the page to `film`.
    pub async fn film(&self, film: &Arc<Film>) -> Result<()> {
        let is_sending = self.tab.film.lock().unwrap().replace(Arc::clone(film)).is_some() || self.tab.is_pictured();
        if is_sending {
            self.send("Page.stopScreencast", json!({})).await?;
        }
        let asked = json!({ "format": "jpeg", "quality": 90, "maxWidth": film.width, "maxHeight": film.height });
        self.send("Page.startScreencast", asked).await.map(drop)
    }

    /// Has the browser send no more pictures than a trace wants.
    pub async fn end_film(&self) -> Result<()> {
        *self.tab.film.lock().unwrap() = None;
        self.send("Page.stopScreencast", json!({})).await?;
        if self.tab.is_pictured() {
            self.send_pictures().await?;
        }
        Ok(())
    }
}
