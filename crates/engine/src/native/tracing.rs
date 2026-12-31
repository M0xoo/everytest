//! `context.tracing` and the `trace` option: what a test did and what its pages looked like, in files that the trace
//! viewer of Playwright opens.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
    rc::{Rc, Weak},
    time::{SystemTime, UNIX_EPOCH},
};

use everytest_language::Name;
use everytest_protocol::mask::Mask;
use serde::Deserialize;
use serde_json::{Value as Json, json};

use super::{
    World,
    browser::{Context, Page, argument},
    events::{ConsoleMessage, Emitter},
    har::Recorder,
    steps,
    value::{Flow, Host, Local, Place, Stop, Thrown, Value},
    web::from_base64,
};
use crate::zip::Archive;

pub const METHODS: &[&str] = &["group", "groupEnd", "start", "startChunk", "stop", "stopChunk"];

/// The version of what a trace consists of.
const VERSION: u32 = 10;

/// Milliseconds since 1970. Everything in a trace counts from there.
fn wall() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0
}

fn call_name(call: u64) -> String {
    format!("call@{call}")
}

/// The traces that go on, which every step is told to.
#[derive(Default)]
pub struct Tracers {
    active: RefCell<Vec<Rc<Tracing>>>,
    calls: Cell<u64>,
    recordings: Cell<u64>,
}

fn next(count: &Cell<u64>) -> u64 {
    count.set(count.get() + 1);
    count.get()
}

impl Tracers {
    pub fn next_call(&self) -> u64 {
        next(&self.calls)
    }

    fn each(&self, tell: impl Fn(&mut Chunk)) {
        for tracing in &*self.active.borrow() {
            if let Some(chunk) = tracing.state.borrow_mut().as_mut().and_then(|state| state.chunk.as_mut()) {
                tell(chunk);
            }
        }
    }

    pub fn begin(&self, step: &Step<'_>) {
        self.each(|chunk| chunk.begin(step));
    }

    pub async fn end(&self, world: &World, call: u64, error: Option<&Stop>, note: Option<&str>) {
        let active = self.active.borrow().clone();
        for tracing in active {
            tracing.look_after(world, call).await;
        }
        self.each(|chunk| chunk.end(call, error, note));
    }

    /// Tells the trace of the whole test what the test printed.
    pub fn printed(&self, text: &str, is_error: bool) {
        let kind = if is_error { "stderr" } else { "stdout" };
        self.each(|chunk| {
            if chunk.is_whole {
                chunk.say(None, json!({ "type": kind, "timestamp": wall(), "text": text }));
            }
        });
    }
}

/// A step that begins.
pub struct Step<'a> {
    pub call: u64,
    /// The step it is a part of, or 0.
    pub parent: u64,
    pub title: &'a str,
    pub kind: &'static str,
    pub place: Option<Place>,
}

/// What to record.
#[derive(Clone, Copy)]
pub struct Wanted {
    pub snapshots: bool,
    pub pictures: bool,
    pub sources: bool,
}

impl Wanted {
    /// What the options say, or `usually` where they say nothing.
    pub fn from_options(options: &Value, usually: bool) -> Self {
        let said = |name| match options.field(name) {
            Value::Undefined => usually,
            said => said.is_true(),
        };
        Self { snapshots: said("snapshots"), pictures: said("screenshots"), sources: said("sources") }
    }
}

/// What happens in a context, or in a test.
pub struct Tracing {
    /// Without one it is about a whole test.
    context: Option<Weak<Context>>,
    state: RefCell<Option<State>>,
}

struct State {
    wanted: Wanted,
    title: Option<String>,
    recorder: Rc<Recorder>,
    chunk: Option<Chunk>,
}

#[derive(Clone)]
struct Event {
    /// The call it is about, if it is about one.
    call: Option<u64>,
    said: Json,
}

/// What a whole test came to.
#[derive(Default)]
pub struct Outcome {
    pub errors: Vec<Json>,
    pub attachments: Vec<Json>,
}

/// What a trace file is made from.
#[derive(Clone)]
struct Chunk {
    title: Option<String>,
    recording: u64,
    began: f64,
    /// Whether it is about every step, and not only those that asked something of its context.
    is_whole: bool,
    events: Vec<Event>,
    files: BTreeMap<String, Vec<u8>>,
    /// The page that a call was about, and what it was looking for there.
    claimed: HashMap<u64, (Weak<Page>, Option<Json>)>,
    parents: HashMap<u64, u64>,
    places: BTreeMap<u64, Place>,
    groups: Vec<u64>,
}

fn page_name(page: &Page) -> String {
    format!("page@{}-{}", page.context.session(), page.id())
}

impl Chunk {
    fn new(world: &World, title: Option<String>, is_whole: bool) -> Self {
        Self {
            title,
            recording: next(&world.tracers.recordings),
            began: wall(),
            is_whole,
            events: Vec::new(),
            files: BTreeMap::new(),
            claimed: HashMap::new(),
            parents: HashMap::new(),
            places: BTreeMap::new(),
            groups: Vec::new(),
        }
    }

    fn say(&mut self, call: Option<u64>, said: Json) {
        self.events.push(Event { call, said });
    }

    fn begin(&mut self, step: &Step<'_>) {
        let parent = Some(step.parent).filter(|parent| self.parents.contains_key(parent)).or(self.groups.last().copied());
        let mut said = json!({
            "type": "before", "callId": call_name(step.call), "startTime": wall(), "title": step.title, "params": {},
            "class": if self.is_whole { "Test" } else { "Frame" }, "method": step.kind,
        });
        if let Some(parent) = parent {
            said["parentId"] = call_name(parent).into();
        }
        if let Some(place) = step.place.clone() {
            let Place { file, position } = &place;
            said["stack"] = json!([{ "file": &**file, "line": position.line, "column": position.column }]);
            self.places.insert(step.call, place);
        }
        self.parents.insert(step.call, parent.unwrap_or_default());
        self.say(Some(step.call), said);
    }

    fn end(&mut self, call: u64, error: Option<&Stop>, note: Option<&str>) {
        if !self.parents.contains_key(&call) {
            return;
        }
        if let Some(note) = note {
            self.say(Some(call), json!({ "type": "log", "callId": call_name(call), "time": wall(), "message": note }));
        }
        let mut said = json!({ "type": "after", "callId": call_name(call), "endTime": wall() });
        if let Some(error) = error {
            said["error"] = describe(error);
        }
        self.say(Some(call), said);
    }

    /// The calls that belong in the file.
    /// Adds what the whole test came to.
    fn conclude(&mut self, Outcome { errors, attachments }: &Outcome) {
        for error in errors {
            self.say(None, json!({ "type": "error", "message": error, "stack": [] }));
        }
        for attachment in attachments {
            let call = u64::MAX - self.events.len() as u64;
            self.parents.insert(call, 0);
            let title = format!("Attach \"{}\"", attachment["name"].as_str().unwrap_or_default());
            self.say(
                Some(call),
                json!({
                    "type": "before", "callId": call_name(call), "startTime": wall(), "class": "Test", "method": "test.attach",
                    "title": title, "params": {}, "stack": [],
                }),
            );
            let mut kept = json!({ "name": attachment["name"], "contentType": attachment["contentType"] });
            let body = match (attachment["path"].as_str(), attachment["body"].as_str()) {
                (Some(path), _) => fs::read(path).ok(),
                (_, Some(body)) => Some(from_base64(body)),
                _ => None,
            };
            if let Some(body) = body {
                let file = format!("attachments/{}", hash(&call_name(call)));
                kept["file"] = file.as_str().into();
                self.files.insert(file, body);
            }
            let done = json!({ "type": "after", "callId": call_name(call), "endTime": wall(), "attachments": [kept] });
            self.say(Some(call), done);
        }
    }

    fn calls(&self) -> BTreeSet<u64> {
        if self.is_whole {
            return self.parents.keys().copied().collect();
        }
        let mut calls = BTreeSet::new();
        for call in self.claimed.keys() {
            let mut call = *call;
            while call != 0 && calls.insert(call) {
                call = self.parents.get(&call).copied().unwrap_or_default();
            }
        }
        calls
    }
}

fn describe(error: &Stop) -> Json {
    let name = match error {
        Stop::Thrown(Value::Error(error)) => {
            let Thrown { name, .. } = &**error;
            name.to_string()
        }
        _ => "Error".to_owned(),
    };
    json!({ "name": name, "message": error.message() })
}

/// The files of one trace, by the names they have in the archive.
pub type Files = BTreeMap<String, Vec<u8>>;

fn hash(text: &str) -> String {
    use sha1::{Digest, Sha1};
    Sha1::digest(text).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn lines(events: impl Iterator<Item = Json>, mask: &Mask) -> Vec<u8> {
    let clean = |mut event| {
        mask.clean_json(&mut event);
        event.to_string() + "\n"
    };
    events.map(clean).collect::<String>().into_bytes()
}

impl Tracing {
    pub fn of_context(context: &Weak<Context>) -> Rc<Self> {
        Rc::new(Self { context: Some(Weak::clone(context)), state: RefCell::default() })
    }

    pub fn of_test() -> Rc<Self> {
        Rc::new(Self { context: None, state: RefCell::default() })
    }

    fn context(&self) -> Option<Rc<Context>> {
        self.context.as_ref()?.upgrade()
    }

    pub fn is_on(&self) -> bool {
        self.state.borrow().as_ref().is_some_and(|state| state.chunk.is_some())
    }

    /// Begins to record.
    pub async fn start(self: &Rc<Self>, world: &Rc<World>, wanted: Wanted, title: Option<String>) -> Flow<()> {
        if self.state.borrow().is_some() {
            return Err(Stop::error("tracing.start: Tracing has been already started"));
        }
        let recorder = Rc::new(Recorder::for_trace());
        *self.state.borrow_mut() = Some(State { wanted, title: title.clone(), recorder, chunk: None });
        if let Some(context) = self.context() {
            for event in ["request", "console"] {
                context.expect(world, event)?;
            }
        }
        self.start_chunk(world, title).await
    }

    async fn start_chunk(self: &Rc<Self>, world: &Rc<World>, title: Option<String>) -> Flow<()> {
        {
            let mut state = self.state.borrow_mut();
            let Some(state) = &mut *state else {
                return Err(Stop::error("tracing.startChunk: Must start tracing before starting a new chunk"));
            };
            let title = title.or_else(|| state.title.clone());
            state.chunk = Some(Chunk::new(world, title, self.context.is_none()));
        }
        {
            let mut active = world.tracers.active.borrow_mut();
            if !active.iter().any(|tracing| Rc::ptr_eq(tracing, self)) {
                active.push(Rc::clone(self));
            }
        }
        let Some(context) = self.context() else { return Ok(()) };
        for page in context.open_pages() {
            self.meet(&page);
            page.tell_plugin(world, "trace", self.request()).await?;
        }
        Ok(())
    }

    /// What the plugin is told about a page.
    pub fn request(&self) -> Json {
        let state = self.state.borrow();
        let on = state.as_ref().and_then(|state| Some((state.wanted, state.chunk.as_ref()?.recording)));
        on.map_or_else(
            || json!({}),
            |(wanted, recording)| json!({ "recording": recording, "snapshots": wanted.snapshots, "pictures": wanted.pictures }),
        )
    }

    fn with_chunk(&self, tell: impl FnOnce(&mut Chunk)) {
        if let Some(chunk) = self.state.borrow_mut().as_mut().and_then(|state| state.chunk.as_mut()) {
            tell(chunk);
        }
    }

    /// Hears of a page of its context.
    pub fn meet(&self, page: &Page) {
        self.with_chunk(|chunk| {
            let about = json!({ "pageId": page_name(page) });
            chunk.say(
                None,
                json!({ "type": "event", "time": wall(), "class": "BrowserContext", "method": "page", "params": about }),
            );
        });
    }

    /// Takes in what the plugin tells of a page for the trace.
    pub fn take(&self, page: &Page, event: &str, data: &Json) {
        #[derive(Deserialize)]
        struct Shown {
            call: String,
            phase: String,
            frame: String,
            is_main: bool,
            snapshot: Json,
        }
        let name = page_name(page);
        self.with_chunk(|chunk| match event {
            "snapshot" => {
                let Ok(Shown { call, phase, frame, is_main, mut snapshot }) = Shown::deserialize(data) else { return };
                let frame = if is_main { format!("frame@{name}") } else { format!("frame@{frame}") };
                let more = json!({
                    "callId": call, "phase": phase, "pageId": name, "frameId": frame, "isMainFrame": is_main,
                    "timestamp": wall(), "wallTime": wall(), "resourceOverrides": [],
                });
                if let (Json::Object(snapshot), Json::Object(more)) = (&mut snapshot, more) {
                    snapshot.extend(more);
                }
                chunk.say(None, json!({ "type": "frame-snapshot", "snapshot": snapshot }));
            }
            "browser" => {
                let said = json!({ "type": "event", "time": wall(), "class": "Browser", "method": "launched", "params": data });
                chunk.say(None, said);
            }
            "input" => {
                let mut said = json!({ "type": "input", "callId": data["call"] });
                if !data["point"].is_null() {
                    said["point"] = data["point"].clone();
                }
                chunk.say(None, said);
            }
            "picture" => {
                let at = data["at"].as_f64().unwrap_or_else(wall);
                let file = format!("screencast/{name}-{}.jpeg", at as u64);
                chunk.files.insert(file.clone(), from_base64(data["data"].as_str().unwrap_or_default()));
                let (width, height) = (&data["width"], &data["height"]);
                chunk.say(
                    None,
                    json!({
                        "type": "screencast-frame", "pageId": name, "file": file, "width": width, "height": height,
                        "timestamp": at, "frameSwapWallTime": at,
                    }),
                );
            }
            _ => {}
        });
    }

    /// Takes in an event of a page.
    pub fn hear(&self, world: &Rc<World>, page: &Rc<Page>, event: &str, value: &Value) {
        let recorder = match &*self.state.borrow() {
            Some(state) => Rc::clone(&state.recorder),
            None => return,
        };
        recorder.hear(world, page, event, value);
        let name = page_name(page);
        match event {
            "console" => {
                let Some(message) = value.as_host::<ConsoleMessage>() else { return };
                let (kind, text, location) = message.describe();
                self.with_chunk(|chunk| {
                    chunk.say(
                        None,
                        json!({
                            "type": "console", "messageType": kind, "text": text, "args": [], "location": location,
                            "time": wall(), "pageId": name,
                        }),
                    );
                });
            }
            "pageerror" | "close" => {
                let (method, about) = if event == "close" {
                    ("pageClosed", json!({ "pageId": name }))
                } else {
                    let error = describe(&Stop::Thrown(value.clone()));
                    ("pageError", json!({ "pageId": name, "error": { "error": error } }))
                };
                self.with_chunk(|chunk| {
                    chunk.say(
                        None,
                        json!({
                            "type": "event", "time": wall(), "class": "BrowserContext", "method": method, "params": about,
                        }),
                    );
                });
            }
            _ => {}
        }
    }

    /// Notes that the running step asks something of `page`, and looks at the page before it does. Answers what the
    /// step is called in the trace.
    pub async fn claim(&self, world: &World, page: &Rc<Page>, target: Option<Json>) -> Option<String> {
        let call = steps::current().filter(|_| self.is_on())?;
        if world.journal.borrow().as_ref().is_some_and(|journal| journal.is_replaying()) {
            return None;
        }
        let mut is_new = false;
        self.with_chunk(|chunk| is_new = chunk.claimed.insert(call, (Rc::downgrade(page), target)).is_none());
        if is_new {
            self.look(world, page, call, "before", None).await;
        }
        Some(call_name(call))
    }

    async fn look(&self, world: &World, page: &Page, call: u64, phase: &str, target: Option<Json>) {
        let wants_it = self.state.borrow().as_ref().is_some_and(|state| state.wanted.snapshots);
        if wants_it && !page.is_closed() {
            let asked = json!({ "call": call_name(call), "phase": phase, "target": target });
            // A page that is gone shows nothing.
            let _ = page.tell_plugin(world, "snapshot", asked).await;
        }
    }

    async fn look_after(&self, world: &World, call: u64) {
        let mut claimed = None;
        self.with_chunk(|chunk| claimed = chunk.claimed.get(&call).cloned());
        if let Some((page, target)) = claimed
            && let Some(page) = page.upgrade()
        {
            self.look(world, &page, call, "after", target).await;
        }
    }

    /// Ends the chunk, and answers its files.
    async fn stop_chunk(self: &Rc<Self>, world: &Rc<World>, is_wanted: bool) -> Flow<Files> {
        world.tracers.active.borrow_mut().retain(|tracing| !Rc::ptr_eq(tracing, self));
        let (chunk, recorder, wanted) = {
            let mut state = self.state.borrow_mut();
            let Some((state, chunk)) = state.as_mut().and_then(|state| state.chunk.take().map(|chunk| (state, chunk))) else {
                return Err(Stop::error("tracing.stopChunk: Must start tracing before stopping"));
            };
            (chunk, Rc::clone(&state.recorder), state.wanted)
        };
        let context = self.context();
        for page in context.iter().flat_map(|context| context.open_pages()) {
            page.tell_plugin(world, "trace", json!({})).await?;
        }
        if !is_wanted {
            return Ok(Files::new());
        }
        Ok(self.files(world, chunk, &recorder, wanted).await)
    }

    /// What the files of a trace say about `chunk`.
    async fn files(&self, world: &Rc<World>, chunk: Chunk, recorder: &Recorder, wanted: Wanted) -> Files {
        let context = self.context();
        let (entries, bodies) = recorder.entries(world).await;
        let resources = entries.into_iter().map(|mut entry| {
            entry["_monotonicTime"] = entry["_at"].take();
            json!({ "type": "resource-snapshot", "snapshot": entry })
        });
        let calls = chunk.calls();
        let context_options =
            |name: &str| context.as_ref().and_then(|context| context.option(name).to_json()).unwrap_or_default();
        let first = json!({
            "version": VERSION, "type": "context-options", "origin": if self.context.is_some() { "library" } else { "testRunner" },
            "browserName": context.as_ref().map_or("", |context| context.browser_name()),
            "options": { "viewport": context_options("viewport"), "isMobile": context_options("isMobile") == json!(true) },
            "platform": super::process::platform(), "wallTime": chunk.began, "monotonicTime": chunk.began,
            "sdkLanguage": "javascript", "testIdAttributeName": world.option("testIdAttribute").as_text().map_or("data-testid", |name| name),
            "title": chunk.title,
        });
        let is_kept = |event: &Event| event.call.is_none_or(|call| calls.contains(&call));
        let events = chunk.events.iter().filter(|event| is_kept(event)).map(|event| event.said.clone());
        let mask = world.console.mask().clone();
        let mut files = chunk.files;
        files.insert("trace.trace".into(), lines([first].into_iter().chain(events), &mask));
        files.insert("trace.network".into(), lines(resources, &mask));
        files.extend(bodies.into_iter().map(|(name, body)| (format!("resources/{name}"), body)));
        let (mut sources, mut stacks) = (Vec::<Rc<Path>>::new(), Vec::new());
        for (call, Place { file, position }) in chunk.places.iter().filter(|(call, _)| calls.contains(call)) {
            let at = sources.iter().position(|known| known == file).unwrap_or_else(|| {
                sources.push(Rc::clone(file));
                sources.len() - 1
            });
            stacks.push(json!([call_name(*call), [[at, position.line, position.column, ""]]]));
        }
        files.insert(
            "trace.stacks".into(),
            json!({ "files": sources.iter().map(|file| &**file).collect::<Vec<_>>(), "stacks": stacks }).to_string().into_bytes(),
        );
        if wanted.sources {
            for file in &sources {
                let ending = file.extension().map(|ending| format!(".{}", ending.to_string_lossy())).unwrap_or_default();
                if let Ok(source) = fs::read(file) {
                    files.insert(format!("src/{}{ending}", hash(&file.display().to_string())), source);
                }
            }
        }
        for (_, content) in files.iter_mut().filter(|(name, _)| !name.starts_with("trace.")) {
            // Pictures and the like have no text.
            if let Ok(mut text) = String::from_utf8(std::mem::take(content)).map_err(|error| *content = error.into_bytes()) {
                mask.clean_known(&mut text);
                *content = text.into_bytes();
            }
        }
        files
    }

    fn end(&self) {
        *self.state.borrow_mut() = None;
    }

    /// Ends it, and answers its files with names that are its own among those of a test.
    pub async fn finish(self: &Rc<Self>, world: &Rc<World>, name: &str, outcome: Option<&Outcome>) -> Files {
        if let Some(outcome) = outcome {
            self.with_chunk(|chunk| chunk.conclude(outcome));
        }
        let files = self.stop_chunk(world, outcome.is_some()).await.unwrap_or_default();
        self.end();
        renamed(files, name)
    }

    /// The files that [`finish`](Self::finish) would answer now, while it goes on.
    pub async fn so_far(&self, world: &Rc<World>, name: &str, outcome: &Outcome) -> Files {
        let now =
            self.state.borrow().as_ref().and_then(|state| Some((state.chunk.clone()?, Rc::clone(&state.recorder), state.wanted)));
        let Some((mut chunk, recorder, wanted)) = now else { return Files::new() };
        chunk.conclude(outcome);
        renamed(self.files(world, chunk, &recorder, wanted).await, name)
    }
}

fn renamed(files: Files, name: &str) -> Files {
    let rename = |file: String| match file.strip_prefix("trace.") {
        Some(kind) => format!("{name}.{kind}"),
        None => file,
    };
    files.into_iter().map(|(file, content)| (rename(file), content)).collect()
}

/// Writes the files of a trace into an archive.
pub fn write(path: &Path, files: &Files) -> std::io::Result<()> {
    let mut archive = Archive::default();
    for (name, content) in files {
        archive.add(name, content);
    }
    path.parent().map_or(Ok(()), fs::create_dir_all)?;
    fs::write(path, archive.finish())
}

impl Host for Tracing {
    fn kind(&self) -> &'static str {
        "tracing"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            // A later attempt would have to do it again.
            world.cannot_repeat();
            let first = argument(&arguments, 0);
            let text = |name: &str| first.field(name).as_text().map(|text| text.to_string());
            match &*method {
                "start" => self.start(&world, Wanted::from_options(&first, false), text("title")).await?,
                "startChunk" => self.start_chunk(&world, text("title")).await?,
                "stopChunk" | "stop" => {
                    let path = text("path").map(|path| world.directory.join(path));
                    if self.is_on() || path.is_some() {
                        let files = self.stop_chunk(&world, path.is_some()).await?;
                        let written = path.as_ref().map_or(Ok(()), |path| write(path, &files));
                        written.map_err(|error| Stop::error(format!("tracing.{method}: cannot write the trace: {error}")))?;
                    }
                    if &*method == "stop" {
                        self.end();
                    }
                }
                "group" => {
                    let call = world.tracers.next_call();
                    let place = world.calling.borrow().clone();
                    let step = Step { call, parent: 0, title: &first.to_text(), kind: "tracingGroup", place };
                    self.with_chunk(|chunk| {
                        chunk.begin(&step);
                        chunk.claimed.insert(call, (Weak::new(), None));
                        chunk.groups.push(call);
                    });
                }
                "groupEnd" => self.with_chunk(|chunk| {
                    if let Some(group) = chunk.groups.pop() {
                        chunk.end(group, None, None);
                    }
                }),
                _ => return Err(Stop::gap(format_args!("tracing.{method}()"))),
            }
            Ok(Value::Undefined)
        })
    }
}
