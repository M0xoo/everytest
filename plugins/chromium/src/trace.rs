//! What pages look like while a test goes on, for looking at it later.

use std::collections::{HashMap, HashSet};

use everytest_plugin_sdk::{Json, PluginError, Result, from_json};
use everytest_web::params::Point;
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue};
use tokio::time::{Duration, Instant};

use crate::{page::Page, tab::World};

const SNAPSHOT: &str = include_str!("snapshot.js");
/// A page that takes longer is busy with something else.
const PATIENCE: Duration = Duration::from_secs(2);
/// Between two pictures, unless there is a video too.
pub const REST: Duration = Duration::from_millis(80);

tokio::task_local! {
    /// The call that whatever runs right now belongs to, if anyone wants to know what the page looks like.
    pub static CALL: Option<String>;
}

/// Whether anyone wants to know what the page looks like.
pub fn is_on() -> bool {
    CALL.try_with(Option::is_some).unwrap_or_default()
}

/// What is known of the snapshots of a tab so far.
#[derive(Default)]
pub struct Trace {
    /// Which recording it is. Snapshots only refer to others of the same one.
    recording: u64,
    /// How many snapshots there are of each frame.
    counts: HashMap<String, u64>,
    /// Frames that the documents around them know about.
    introduced: HashSet<(String, i64)>,
}

#[derive(Deserialize)]
pub struct Tracing {
    /// Nothing ends it.
    recording: Option<u64>,
    #[serde(default)]
    snapshots: bool,
    #[serde(default)]
    pictures: bool,
}

impl Tracing {
    pub fn is_on(&self) -> bool {
        self.recording.is_some()
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Before,
    /// Right before the input goes in.
    Action,
    After,
}

impl Page {
    /// Begins or ends a trace.
    pub async fn trace(&self, wanted: &Tracing) -> Result<()> {
        let recording = wanted.recording.filter(|_| wanted.snapshots);
        *self.tab.trace.lock().await = recording.map(|recording| Trace { recording, ..Trace::default() });
        let has_pictures = wanted.recording.is_some() && wanted.pictures;
        self.tab.set_pictured(has_pictures);
        // A film has the browser send them already.
        if self.tab.film.lock().unwrap().is_some() {
            return Ok(());
        }
        if has_pictures { self.send_pictures().await } else { self.send("Page.stopScreencast", json!({})).await.map(drop) }
    }

    /// Has the browser send the pictures of a trace.
    pub async fn send_pictures(&self) -> Result<()> {
        let asked = json!({ "format": "jpeg", "quality": 60, "maxWidth": 800, "maxHeight": 800 });
        self.send("Page.startScreencast", asked).await.map(drop)
    }

    /// Tells what every document of the tab looks like. `target` is what the call is about.
    pub async fn snapshot(&self, call: &str, phase: Phase, target: Option<&RawValue>) {
        #[derive(Serialize)]
        struct Told<'a> {
            call: &'a str,
            phase: Phase,
            frame: &'a str,
            is_main: bool,
            snapshot: Json,
        }
        let trace = &mut *self.tab.trace.lock().await;
        let Some(trace) = trace else { return };
        // A dialog keeps every script waiting.
        if self.tab.state.borrow().dialog.is_some() || self.tab.state.borrow().closed {
            return;
        }
        let deadline = Instant::now() + PATIENCE;
        let mut frames: Vec<_> = self.tab.state.borrow().frames.keys().cloned().collect();
        frames.sort_by_key(|frame| *frame != self.tab.root);
        for frame in &frames[1..] {
            self.introduce_frame(trace, frame).await;
        }
        let place = match target {
            Some(target) => self.locate_now(target).await,
            None => None,
        };
        for frame in frames {
            let number = trace.counts.get(&frame).copied().unwrap_or_default();
            let target = place.as_ref().filter(|(place, _)| *place == frame).map(|(_, target)| target);
            let asked = json!([{ "value": trace.recording }, { "value": number }, { "value": target }]);
            let Ok(Some(snapshot)) = self.take_snapshot(&frame, asked, deadline).await else { continue };
            trace.counts.insert(frame.clone(), number + 1);
            self.tab.report("snapshot", &Told { call, phase, is_main: frame == self.tab.root, frame: &frame, snapshot });
        }
    }

    async fn take_snapshot(&self, frame: &str, asked: serde_json::Value, deadline: Instant) -> Result<Option<Json>> {
        const TAKE: &str = "(recording, number, target) => globalThis.__everytestSnapshot?.take(recording, number, __everytest.query(target)) ?? null";
        if self.tab.state.borrow().frames.get(frame).is_none_or(|frame| frame.context(World::Injected).is_none()) {
            return Ok(None);
        }
        let taken = self.run(World::Injected, frame, TAKE, asked.clone(), deadline).await?;
        if taken.as_ref().is_none_or(|taken| taken.get() != "null") {
            return Ok(taken);
        }
        self.run(World::Injected, frame, &install(), json!([]), deadline).await?;
        self.run(World::Injected, frame, TAKE, asked, deadline).await
    }

    /// Tells the document around a frame which one it is.
    async fn introduce_frame(&self, trace: &mut Trace, frame: &str) {
        let around = {
            let state = self.tab.state.borrow();
            let parent = state.frames.get(frame).and_then(|frame| frame.parent.clone());
            parent.and_then(|parent| Some((state.frames.get(&parent)?.context(World::Injected)?, parent)))
        };
        let Some((context, parent)) = around else { return };
        if trace.introduced.contains(&(frame.to_owned(), context)) {
            return;
        }
        let introduced = async {
            let deadline = Instant::now() + PATIENCE;
            self.run(World::Injected, &parent, &install(), json!([]), deadline).await?;
            let function = "function (frame) { __everytestSnapshot.show(this, frame); }";
            self.tell_owner(&parent, context, frame, function, json!([{ "value": format!("frame@{frame}") }])).await?;
            Ok::<_, PluginError>(())
        };
        if introduced.await.is_ok() {
            trace.introduced.insert((frame.to_owned(), context));
        }
    }

    /// Tells what the page looks like right before input goes in, and where.
    pub async fn before_input(&self, point: Option<Point>, target: Option<&RawValue>) {
        let Ok(Some(call)) = CALL.try_with(Clone::clone) else { return };
        self.tab.report("input", &json!({ "call": call, "point": point }));
        self.snapshot(&call, Phase::Action, target).await;
    }
}

fn install() -> String {
    format!("() => {{ globalThis.__everytestSnapshot ??= {SNAPSHOT}; }}")
}

/// A picture of the tab, as the browser tells of it.
pub fn picture(event: &crate::cdp::Event) -> Option<(serde_json::Value, serde_json::Value)> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Told {
        data: String,
        metadata: serde_json::Value,
        session_id: i64,
    }
    let Told { data, metadata, session_id } = event.parse().ok()?;
    let at = metadata["timestamp"].as_f64().map(|at| at * 1000.0);
    let size = |name: &str| metadata[name].clone();
    let told = json!({ "data": data, "at": at, "width": size("deviceWidth"), "height": size("deviceHeight") });
    Some((told, json!({ "sessionId": session_id })))
}

/// The parameters of `snapshot`.
#[derive(Deserialize)]
pub struct Wanted<'a> {
    pub call: String,
    pub phase: Phase,
    #[serde(borrow)]
    pub target: Option<&'a RawValue>,
}

/// The call that an action belongs to.
pub fn call_of(params: Option<&RawValue>) -> Option<String> {
    #[derive(Deserialize)]
    struct Traced {
        #[serde(default)]
        traced: Option<String>,
    }
    params.filter(|params| params.get().contains("\"traced\"")).and_then(|params| from_json::<Traced>(Some(params)).ok()?.traced)
}
