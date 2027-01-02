//! What Studio knows of each test, put together from what the engine tells.

use std::{cell::OnceCell, path::Path, sync::Arc, time::Instant};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_protocol::event::{Event, Listed, Problem, Seen, Shown};
use rune::Image;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    New,
    Waiting,
    Running,
    Passed,
    Failed,
    /// It failed, and the project says that this is fine for now.
    Aside,
    Skipped,
    /// It was running when its run was stopped.
    Stopped,
}

impl Status {
    /// What came of a test, if `event` says that it ended.
    pub fn after(event: &Event) -> Option<Self> {
        let Event::Ended { status, is_failure, is_aside, .. } = event else { return None };
        Some(match &**status {
            "skipped" => Self::Skipped,
            "interrupted" => Self::Stopped,
            _ if *is_aside => Self::Aside,
            // Older versions did not say it.
            _ if is_failure.unwrap_or(status != "passed") => Self::Failed,
            _ => Self::Passed,
        })
    }

    /// Whether something went wrong in the test, whatever that means for its run.
    pub fn is_bad(self) -> bool {
        matches!(self, Self::Failed | Self::Aside)
    }
}

#[derive(Debug)]
pub struct Step {
    pub id: u64,
    pub parent: u64,
    pub title: String,
    pub start: f64,
    pub duration: Option<f64>,
    pub error: Option<String>,
    pub line: Option<u32>,
}

impl Step {
    pub fn end(&self, now: f64) -> f64 {
        self.duration.map_or(now.max(self.start), |duration| self.start + duration)
    }
}

pub enum Look {
    Picture { bytes: Arc<[u8]>, size: [f32; 2], small: OnceCell<Image> },
    Text(String),
}

impl Look {
    pub fn picture(bytes: Vec<u8>) -> Option<Self> {
        Some(Self::Picture { size: size_of(&bytes)?, bytes: bytes.into(), small: OnceCell::new() })
    }
}

pub struct Frame {
    pub at: f64,
    pub look: Look,
}

pub struct Request {
    pub start: f64,
    pub duration: f64,
    pub what: String,
    pub is_bad: bool,
}

pub struct Test {
    pub listed: Listed,
    pub status: Status,
    pub steps: Vec<Step>,
    pub frames: Vec<Frame>,
    pub requests: Vec<Request>,
    pub seen: Option<Seen>,
    pub errors: Vec<Problem>,
    pub page_errors: Vec<String>,
    /// Until when it is set aside, and why.
    pub aside: Option<String>,
    pub duration: f64,
    /// How often it failed before this try.
    pub failures: u32,
    /// Whether it waits where it stopped.
    pub is_kept: bool,
    /// How far the clock of an attempt that carries on is behind.
    pub lead: f64,
    /// When it began, as long as someone hears it do so.
    pub heard: Option<Instant>,
    /// The steps the attempt before had done, as long as this one goes over them.
    before: Vec<Step>,
}

/// Width and height of a PNG or a JPEG.
fn size_of(bytes: &[u8]) -> Option<[f32; 2]> {
    let number = |at: usize| Some(f32::from(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?])));
    if bytes.starts_with(b"\x89PNG") {
        return Some([number(18)?, number(22)?]);
    }
    let mut at = 2;
    loop {
        let marker = *bytes.get(at + 1)?;
        if matches!(marker, 0xc0..=0xc3) {
            return Some([number(at + 7)?, number(at + 5)?]);
        }
        at += 2 + number(at + 2)? as usize;
    }
}

impl Test {
    pub fn new(listed: Listed) -> Self {
        Self {
            listed,
            status: Status::New,
            steps: Vec::new(),
            frames: Vec::new(),
            requests: Vec::new(),
            seen: None,
            errors: Vec::new(),
            page_errors: Vec::new(),
            aside: None,
            duration: 0.0,
            failures: 0,
            is_kept: false,
            lead: 0.0,
            heard: None,
            before: Vec::new(),
        }
    }

    pub fn title(&self) -> &str {
        self.listed.titles.last().map_or("", String::as_str)
    }

    pub fn is_flaky(&self) -> bool {
        self.status == Status::Passed && self.failures > 0
    }

    pub fn failed_step(&self) -> Option<&Step> {
        // The test may have caught the error of a step and failed for another reason.
        let is_reason = |error: &String| self.errors.is_empty() || self.errors.iter().any(|own| own.message.contains(error));
        // Of a step and the one around it, the inner one says what went wrong.
        self.steps.iter().rfind(|step| step.error.as_ref().is_some_and(is_reason))
    }

    pub fn depth(&self, step: &Step) -> usize {
        let above = |step: &Step| (step.parent != 0).then(|| self.steps.iter().rfind(|other| other.id == step.parent))?;
        std::iter::successors(above(step), |step| above(step)).count()
    }

    /// The place in the list of the last picture from before `at`.
    pub fn frame_at(&self, at: f64) -> Option<usize> {
        self.frames.partition_point(|frame| frame.at <= at).checked_sub(1)
    }

    /// The line of `problem`, if it is in the file of the test.
    pub fn line_of(&self, problem: &Problem) -> Option<u32> {
        problem.line.filter(|_| problem.file.as_ref() == Some(&self.listed.file))
    }

    /// When the screen shows what `step` did.
    pub fn after(&self, step: &Step, now: f64) -> f64 {
        let end = step.end(now);
        let next = self.steps.iter().map(|step| step.start).find(|start| *start >= end).unwrap_or(f64::MAX);
        self.frames.iter().map(|frame| frame.at).find(|at| (end..=next).contains(at)).unwrap_or(end)
    }

    /// The step that goes on at `at`, or the last one before.
    pub fn step_at(&self, at: f64) -> Option<&Step> {
        self.steps.iter().rfind(|step| step.start <= at)
    }

    /// The names of the surfaces it runs on.
    pub fn runs_on(&self, plugin: &str) -> bool {
        self.listed.plugins.iter().any(|name| name == plugin)
    }

    fn begin(&mut self, attempt: u32, carries_on: bool) {
        if attempt == 0 {
            self.failures = 0;
        } else if !carries_on && self.status.is_bad() {
            self.failures += 1;
        }
        let stopped = self.steps.iter().rfind(|step| step.parent == 0 && step.error.is_some()).map(|step| step.start);
        self.before.clear();
        self.lead = 0.0;
        if let Some(stopped) = stopped.filter(|_| carries_on) {
            self.lead = stopped;
            self.before = std::mem::take(&mut self.steps);
            self.before.retain(|step| step.start < stopped);
            self.frames.retain(|frame| frame.at < stopped);
            self.requests.retain(|request| request.start < stopped);
        } else {
            self.steps.clear();
            self.frames.clear();
            self.requests.clear();
        }
        self.status = Status::Running;
        self.heard = Some(Instant::now());
        self.is_kept = false;
        self.seen = None;
        self.errors.clear();
        self.page_errors.clear();
        self.duration = self.lead;
    }

    /// Takes in what `event` says about this test.
    pub fn hear(&mut self, event: Event) {
        if let Some(status) = Status::after(&event) {
            self.status = status;
        }
        match event {
            Event::Began { attempt, carries_on, .. } => self.begin(attempt, carries_on),
            Event::StepBegan { step, parent, title, start, file, line, .. } => {
                let start = start + self.lead;
                let line = line.filter(|_| file.as_ref() == Some(&self.listed.file));
                self.duration = self.duration.max(start);
                self.steps.push(Step { id: step, parent, title, start, duration: None, error: None, line });
            }
            Event::StepEnded { step, duration, title, error, kept, .. } => {
                let Some(at) = self.steps.iter().position(|known| known.id == step) else { return };
                let known = &mut self.steps[at];
                if let Some(title) = title {
                    known.title = title;
                }
                known.duration = Some(duration);
                known.error = error;
                if kept && let Some(before) = self.before.iter().find(|before| before.title == known.title) {
                    (known.start, known.duration) = (before.start, before.duration);
                    let id = before.id;
                    self.before.retain(|before| before.id != id);
                }
                self.duration = self.duration.max(known.end(0.0));
            }
            Event::Screen { at, shows, .. } => {
                let look = match shows {
                    Shown::Text(text) => Look::Text(text),
                    // Whoever tells of it puts the picture itself there.
                    Shown::File(_) => return,
                    Shown::Picture(picture) => {
                        let Ok(bytes) = BASE64_STANDARD.decode(picture) else { return };
                        let Some(look) = Look::picture(bytes) else { return };
                        look
                    }
                };
                let at = at + self.lead;
                self.duration = self.duration.max(at);
                self.frames.push(Frame { at, look });
            }
            Event::Request { start, duration, method, url, status, error, .. } => {
                let answer = error.clone().or(status.map(|status| status.to_string())).unwrap_or_default();
                self.requests.push(Request {
                    start: start + self.lead,
                    duration,
                    what: format!("{method} {url}\n{answer}, {}", crate::words::time(duration)),
                    is_bad: error.is_some() || status.is_some_and(|status| status >= 400),
                });
            }
            Event::Seen { view, .. } => self.seen = Some(view),
            Event::Ended { duration, kept, errors, page_errors, annotations, .. } => {
                self.aside = annotations.into_iter().find(|note| note.kind == "set aside").and_then(|note| note.description);
                self.duration = self.duration.max(duration + self.lead);
                (self.is_kept, self.errors, self.page_errors) = (kept, errors, page_errors);
            }
            Event::Run(_) | Event::Found { .. } | Event::Stuck { .. } | Event::Printed { .. } | Event::Finished { .. } => {}
        }
    }
}

/// The test that `event` is about.
pub fn about(event: &Event) -> Option<&str> {
    match event {
        Event::Began { test, .. }
        | Event::StepBegan { test, .. }
        | Event::StepEnded { test, .. }
        | Event::Stuck { test, .. }
        | Event::Screen { test, .. }
        | Event::Request { test, .. }
        | Event::Seen { test, .. }
        | Event::Ended { test, .. } => Some(test),
        Event::Run(_) | Event::Found { .. } | Event::Printed { .. } | Event::Finished { .. } => None,
    }
}

/// `file` as seen from `root`.
pub fn short<'a>(file: &'a Path, root: &Path) -> &'a Path {
    file.strip_prefix(root).unwrap_or(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(json: &str) -> Event {
        serde_json::from_str(json).unwrap()
    }

    fn step(test: &mut Test, id: u64, title: &str, start: f64, duration: f64, error: Option<&str>, kept: bool) {
        let began = serde_json::json!({
            "event": "step_began", "test": "t", "step": id, "parent": 0, "title": title, "kind": "call", "start": start,
            "file": "/a.spec.ts", "line": id,
        });
        test.hear(event(&began.to_string()));
        let ended = serde_json::json!({
            "event": "step_ended", "test": "t", "step": id, "duration": duration, "error": error, "kept": kept,
        });
        test.hear(event(&ended.to_string()));
    }

    #[test]
    fn carrying_on_keeps_the_time_line_of_the_steps_before() {
        let listed = r#"{"id":"t","project":"","file":"/a.spec.ts","line":1,"titles":["a"],"plugins":[]}"#;
        let mut test = Test::new(serde_json::from_str(listed).unwrap());
        test.hear(event(r#"{"event":"began","test":"t","attempt":0,"carries_on":false,"at":0,"worker":0}"#));
        step(&mut test, 1, "open()", 10.0, 90.0, None, false);
        test.hear(event(r#"{"event":"screen","test":"t","at":100,"shows":{"text":"one"}}"#));
        step(&mut test, 2, "save()", 200.0, 3000.0, Some("no"), false);
        test.hear(event(r#"{"event":"screen","test":"t","at":900,"shows":{"text":"waiting"}}"#));
        test.hear(event(
            r#"{"event":"ended","test":"t","status":"failed","duration":3200,"kept":true,"errors":[],"page_errors":[]}"#,
        ));
        assert!(test.is_kept && test.status == Status::Failed);

        test.hear(event(r#"{"event":"began","test":"t","attempt":1,"carries_on":true,"at":0,"worker":0}"#));
        step(&mut test, 7, "open()", 0.5, 0.1, None, true);
        step(&mut test, 8, "save()", 1.0, 20.0, None, false);
        let steps: Vec<_> = test.steps.iter().map(|step| (step.start, step.duration.unwrap())).collect();
        assert_eq!(steps, [(10.0, 90.0), (201.0, 20.0)]);
        assert_eq!(test.frames.len(), 1);
        assert_eq!(test.duration, 221.0);
    }

    #[test]
    fn reads_the_size_of_a_picture() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x01\x86\0\0\x02\xf8";
        assert_eq!(size_of(png), Some([390.0, 760.0]));
        let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xc0, 0, 11, 8, 2, 0xf8, 1, 0x86, 3];
        assert_eq!(size_of(&jpeg), Some([390.0, 760.0]));
        assert_eq!(size_of(&jpeg[..9]), None);
    }
}
