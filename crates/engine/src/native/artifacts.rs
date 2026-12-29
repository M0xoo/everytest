//! What a test leaves behind for whoever looks at it later: videos and pictures of its pages.

use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_language::Name;
use everytest_protocol::Shot;
use serde_json::json;
use tokio::{
    sync::{Notify, OnceCell},
    time::{Instant, timeout},
};

use super::{
    World,
    browser::{Context, Page, argument, options, parsed},
    plugin::Connection,
    scripts::picture_in,
    snapshots,
    steps::{RunningTest, record},
    tracing::{self, Files, Outcome, Tracing, Wanted},
    value::{Fields, Flow, Host, Local, Stop, Value},
    windows::downloads_of,
};

pub const METHODS: &[&str] = &["video"];

/// How long a picture may take.
const PATIENCE: Duration = Duration::from_secs(5);

/// When to record something, and when to keep it.
struct Mode(String);

impl Mode {
    /// Of an option that is a mode, or an object with one.
    fn of(option: &Value) -> Self {
        let named = option.as_text().map(|text| text.to_string());
        Self(named.or_else(|| option.field("mode").as_text().map(|text| text.to_string())).unwrap_or_default())
    }

    fn records(&self, retry: f64) -> bool {
        match &*self.0 {
            "on" | "retain-on-failure" | "retain-on-failure-and-retries" => true,
            "on-first-retry" | "retry-with-trace" | "retry-with-video" => retry == 1.0,
            "on-all-retries" => retry > 0.0,
            "retain-on-first-failure" => retry == 0.0,
            _ => false,
        }
    }

    fn keeps(&self, retry: f64, has_failed: bool) -> bool {
        match &*self.0 {
            "retain-on-failure" | "retain-on-first-failure" => has_failed,
            "retain-on-failure-and-retries" => has_failed || retry > 0.0,
            _ => true,
        }
    }

    /// Whether a test that came to its end gets pictures.
    fn takes_picture(&self, retry: f64, has_failed: bool) -> bool {
        match &*self.0 {
            "on" => true,
            "only-on-failure" => has_failed,
            "on-first-failure" => has_failed && retry == 0.0,
            _ => false,
        }
    }

    /// Whether a page that closes before the end of the test may still be wanted.
    fn may_take_picture(&self, retry: f64) -> bool {
        self.takes_picture(retry, true)
    }
}

/// What there is of a running test so far.
#[derive(Default)]
pub struct Artifacts {
    /// Pages that need no other picture.
    pictured: RefCell<Vec<Weak<Page>>>,
    /// Pictures of pages that closed before it was known whether anyone wants them.
    waiting: RefCell<Vec<Vec<u8>>>,
    videos: Cell<usize>,
    /// When each video that was attached begins.
    video_starts: RefCell<Vec<(PathBuf, Instant)>>,
    trace: RefCell<Option<Rc<Tracing>>>,
    /// What the traces of its contexts came to.
    traces: RefCell<Files>,
    traced: Cell<usize>,
}

impl Artifacts {
    /// Goes on with what there is of an earlier run of the test.
    pub fn take_over(&self, before: &Self) {
        self.waiting.swap(&before.waiting);
        self.videos.swap(&before.videos);
        self.trace.swap(&before.trace);
        self.traces.swap(&before.traces);
        self.traced.swap(&before.traced);
    }
}

/// When the videos of a test begin, in milliseconds since it did.
pub fn video_starts(test: &RunningTest) -> Vec<(PathBuf, f64)> {
    let since = |at: Instant| match at.checked_duration_since(test.started) {
        Some(later) => later.as_secs_f64() * 1000.0,
        None => -(test.started - at).as_secs_f64() * 1000.0,
    };
    test.artifacts.video_starts.borrow().iter().map(|(path, at)| (path.clone(), since(*at))).collect()
}

fn retry(test: &RunningTest) -> f64 {
    test.info.field("retry").as_number().unwrap_or_default()
}

fn has_failed(test: &RunningTest) -> bool {
    !test.info.field("status").is_identical(&test.info.field("expectedStatus")) || !test.soft_errors.borrow().is_empty()
}

fn output(test: &RunningTest) -> PathBuf {
    PathBuf::from(test.info.field("outputDir").to_text())
}

fn attach(test: &RunningTest, name: &str, kind: &str, path: &Path) {
    let path = Value::from(path.display().to_string());
    test.add(
        "attachments",
        Value::object([("name", name.into()), ("path", path), ("contentType", kind.into())].map(named).into_iter().collect()),
    );
}

fn named((name, value): (&str, Value)) -> (Name, Value) {
    (name.into(), value)
}

fn attach_video(test: &RunningTest, kind: &str, path: &Path, began: Instant) {
    attach(test, "video", kind, path);
    test.artifacts.video_starts.borrow_mut().push((path.to_owned(), began));
}

/// Begins the trace that the `trace` option asks for.
pub async fn begin_trace(world: &Rc<World>, test: &RunningTest) -> Flow<()> {
    let option = world.option("trace");
    if test.artifacts.trace.borrow().is_some() || !Mode::of(&option).records(retry(test)) {
        return Ok(());
    }
    let trace = Tracing::of_test();
    trace.start(world, Wanted::from_options(&option, true), Some(trace_title(test))).await?;
    *test.artifacts.trace.borrow_mut() = Some(trace);
    for context in open_contexts(world) {
        trace_context(world, &context).await?;
    }
    Ok(())
}

fn trace_title(test: &RunningTest) -> String {
    let Value::List(titles) = test.info.field("titlePath") else { return String::new() };
    let titles: Vec<_> = titles.borrow().iter().map(Value::to_text).collect();
    let line = test.info.field("line").to_text();
    titles
        .iter()
        .enumerate()
        .map(|(at, title)| if at == 0 { format!("{title}:{line}") } else { title.clone() })
        .collect::<Vec<_>>()
        .join(" › ")
}

/// Has a context say what happens in it, if the test has a trace.
pub async fn trace_context(world: &Rc<World>, context: &Rc<Context>) -> Flow<()> {
    let Some(test) = world.test().filter(|test| test.artifacts.trace.borrow().is_some()) else { return Ok(()) };
    context.tracing.start(world, Wanted::from_options(&world.option("trace"), true), Some(trace_title(&test))).await
}

async fn end_trace_of(world: &Rc<World>, test: &RunningTest, context: &Context) {
    if test.artifacts.trace.borrow().is_some() && context.tracing.is_on() {
        let count = test.artifacts.traced.get();
        test.artifacts.traced.set(count + 1);
        let files = context.tracing.finish(world, &format!("{count}-trace"), Some(&Outcome::default())).await;
        test.artifacts.traces.borrow_mut().extend(files);
    }
}

/// Ends the trace of the test, and keeps it if that is wanted.
pub async fn settle_trace(world: &Rc<World>, test: &RunningTest) {
    if test.artifacts.trace.borrow().is_none() {
        return;
    }
    for context in open_contexts(world) {
        end_trace_of(world, test, &context).await;
    }
    let Some(trace) = test.artifacts.trace.take() else { return };
    let mut files = test.artifacts.traces.take();
    let is_kept = Mode::of(&world.option("trace")).keeps(retry(test), has_failed(test));
    let outcome = is_kept.then(|| outcome(test));
    files.extend(trace.finish(world, "test", outcome.as_ref()).await);
    let path = output(test).join("trace.zip");
    if is_kept && tracing::write(&path, &files).is_ok() {
        attach(test, "trace", "application/zip", &path);
    }
}

fn outcome(test: &RunningTest) -> Outcome {
    let told = |name| match test.info.field(name) {
        Value::List(list) => list.borrow().clone(),
        _ => Vec::new(),
    };
    Outcome {
        errors: told("errors").into_iter().map(|error| Stop::Thrown(error).message().into()).collect(),
        attachments: told("attachments").iter().filter_map(Value::to_json).collect(),
    }
}

/// Leaves what is wanted of a test that waits to be carried on, as it may never come to its end.
pub async fn leave_so_far(world: &Rc<World>, test: &RunningTest) -> Flow<()> {
    take_pictures(world, test).await;
    if Mode::of(&world.option("video")).keeps(retry(test), has_failed(test)) {
        for context in open_contexts(world).iter().filter(|context| context.is_filmed_for_test()) {
            let videos = context.videos.borrow().clone();
            for video in videos {
                let path = video.place(test);
                if video.save_so_far(world, &path).await.is_ok() {
                    video.attach(test, path);
                }
            }
        }
        let connections = test.connections.borrow().clone();
        for connection in connections.iter().filter(|connection| connection.is_filmed()) {
            keep_film(world, test, connection).await?;
        }
    }
    let trace = test.artifacts.trace.borrow().clone();
    let Some(trace) = trace.filter(|_| Mode::of(&world.option("trace")).keeps(retry(test), has_failed(test))) else {
        return Ok(());
    };
    let mut files = test.artifacts.traces.borrow().clone();
    for (index, context) in open_contexts(world).iter().enumerate() {
        let name = format!("{}-trace", test.artifacts.traced.get() + index);
        files.extend(context.tracing.so_far(world, &name, &Outcome::default()).await);
    }
    files.extend(trace.so_far(world, "test", &outcome(test)).await);
    let path = output(test).join("trace.zip");
    if tracing::write(&path, &files).is_ok() {
        attach(test, "trace", "application/zip", &path);
    }
    Ok(())
}

/// Goes on with what [`leave_so_far`] brought to an end.
pub async fn go_on(world: &World, test: &RunningTest) -> Flow<()> {
    let connections = test.connections.borrow().clone();
    for connection in connections {
        connection.is_pictured.set(false);
        if !connection.is_filmed() {
            film_fixture(world, &connection).await?;
        }
    }
    Ok(())
}

fn open_contexts(world: &World) -> Vec<Rc<Context>> {
    let known = world.line.contexts.borrow();
    let mut contexts: Vec<_> =
        known.iter().filter_map(|(session, context)| Some((session.clone(), context.upgrade()?))).collect();
    contexts.sort_by(|(one, _), (other, _)| one.cmp(other));
    contexts.into_iter().map(|(_, context)| context).collect()
}

/// What the `video` option makes of the options of the test's own context.
pub fn film(world: &World, video: &Value, context: &mut Fields) {
    let is_filmed = world.test().is_some_and(|test| Mode::of(video).records(retry(&test)));
    if is_filmed && context.get("recordVideo").is_none_or(Value::is_nothing) {
        let asked = ["size", "fps"].map(|name| (name, video.field(name)));
        let all = asked.into_iter().chain([("dir", downloads_of(world).display().to_string().into()), ("isOfTest", true.into())]);
        context.insert("recordVideo".into(), Value::object(all.map(named).collect()));
    }
}

/// Adds the videos of the test's own context to what the test attached. The context is about to close, or closed.
pub async fn close(world: &Rc<World>, context: &Rc<Context>) -> Flow<()> {
    let option = world.option("video");
    let test = world.test().filter(|_| context.is_filmed_for_test());
    if let Some(test) = &test
        && !Mode::of(&option).keeps(retry(test), has_failed(test))
    {
        context.videos.borrow_mut().drain(..).for_each(|video| video.forget());
    }
    if !context.is_closed() {
        before_close(world, context).await;
        context.close(world).await?;
    }
    let Some(test) = test else { return Ok(()) };
    for video in context.videos.take() {
        let path = video.place(&test);
        // A page that never showed anything has no video.
        if video.copy(&path).is_ok() {
            video.attach(&test, path);
        }
        video.forget();
    }
    Ok(())
}

/// Where the next video of a test belongs, without an extension.
fn next_video(test: &RunningTest) -> PathBuf {
    let count = test.artifacts.videos.get();
    output(test).join(if count == 0 { "video".to_owned() } else { format!("video-{count}") })
}

/// Films the fixture of a plugin if the test wants videos.
pub async fn film_fixture(world: &World, connection: &Connection) -> Flow<()> {
    let option = world.option("video");
    if !world.test().is_some_and(|test| Mode::of(&option).records(retry(&test))) {
        return Ok(());
    }
    let size = option.field("size");
    let shot = Shot { width: size.field("width").as_number(), height: size.field("height").as_number() };
    connection.film(world, shot).await
}

/// Keeps what is wanted of the fixture of a plugin that is about to close.
pub async fn before_close_fixture(world: &World, connection: &Connection) -> Flow<()> {
    let Some(test) = world.test() else { return Ok(()) };
    picture_fixture(world, &test, connection).await;
    if !connection.is_filmed() {
        return Ok(());
    }
    if !Mode::of(&world.option("video")).keeps(retry(&test), has_failed(&test)) {
        return connection.end_film(world, None).await.map(drop);
    }
    keep_film(world, &test, connection).await
}

/// Ends the film of the fixture of a plugin, and keeps it.
async fn keep_film(world: &World, test: &RunningTest, connection: &Connection) -> Flow<()> {
    let path = next_video(test);
    fs::create_dir_all(output(test)).map_err(|error| Stop::error(format!("cannot write {}: {error}", path.display())))?;
    if let Some(path) = connection.end_film(world, Some(&path)).await? {
        test.artifacts.videos.set(test.artifacts.videos.get() + 1);
        attach_video(test, video_type(&path), &path, connection.film_began.get());
    }
    Ok(())
}

fn video_type(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("gif") => "image/gif",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        _ => "application/octet-stream",
    }
}

/// Takes a picture of the fixture of a plugin if the test wants one and has none yet.
async fn picture_fixture(world: &World, test: &RunningTest, connection: &Connection) {
    let is_wanted = Mode::of(&world.option("screenshot")).takes_picture(retry(test), has_failed(test));
    if !is_wanted || connection.is_pictured.replace(true) {
        return;
    }
    let taken = timeout(PATIENCE, connection.picture(world)).await.ok().flatten();
    if let Some(picture) = taken.and_then(|picture| BASE64_STANDARD.decode(picture).ok()) {
        keep_picture(test, &picture);
    }
}

/// Sees to what is wanted of a context once the test is over.
pub async fn before_close(world: &Rc<World>, context: &Rc<Context>) {
    let (option, Some(test)) = (world.option("screenshot"), world.test()) else { return };
    end_trace_of(world, &test, context).await;
    if Mode::of(&option).may_take_picture(retry(&test)) {
        for page in context.open_pages() {
            if let Some(picture) = picture(world, &test, &option, &page).await {
                test.artifacts.waiting.borrow_mut().push(picture);
            }
        }
    }
}

/// Takes the pictures a test gets when its function is over.
pub async fn take_pictures(world: &Rc<World>, test: &RunningTest) {
    let option = world.option("screenshot");
    if !Mode::of(&option).takes_picture(retry(test), has_failed(test)) {
        return;
    }
    for page in open_contexts(world).iter().flat_map(|context| context.open_pages()) {
        if let Some(picture) = picture(world, test, &option, &page).await {
            keep_picture(test, &picture);
        }
    }
    let connections = test.connections.borrow().clone();
    for connection in connections {
        picture_fixture(world, test, &connection).await;
    }
}

/// Keeps the pictures of pages that closed early, or forgets them.
pub fn settle_pictures(world: &World, test: &RunningTest) {
    let waiting = test.artifacts.waiting.take();
    if Mode::of(&world.option("screenshot")).takes_picture(retry(test), has_failed(test)) {
        waiting.iter().for_each(|picture| keep_picture(test, picture));
    }
}

fn keep_picture(test: &RunningTest, picture: &[u8]) {
    let Value::List(attached) = test.info.field("attachments") else { return };
    let count = attached.borrow().iter().filter(|item| item.field("name").to_text() == "screenshot").count();
    let outcome = if has_failed(test) { "failed" } else { "finished" };
    let path = output(test).join(format!("test-{outcome}-{}.png", count + 1));
    if fs::create_dir_all(output(test)).and_then(|()| fs::write(&path, picture)).is_ok() {
        attach(test, "screenshot", "image/png", &path);
    }
}

async fn picture(world: &Rc<World>, test: &RunningTest, option: &Value, page: &Rc<Page>) -> Option<Vec<u8>> {
    let page_of = Rc::downgrade(page);
    {
        let mut pictured = test.artifacts.pictured.borrow_mut();
        if pictured.iter().any(|known| known.ptr_eq(&page_of)) {
            return None;
        }
        pictured.push(page_of);
    }
    let asked = snapshots::picture(world, &options(Some(option)), &[("caret", "initial")]).ok()?;
    let taken = timeout(PATIENCE, page.ask(world, "screenshot", asked, None)).await.ok()?.ok()?;
    Some(picture_in(taken.as_ref()))
}

/// How the pages of a context are filmed.
pub struct Filming {
    folder: PathBuf,
    width: f64,
    height: f64,
    fps: Option<f64>,
    is_of_test: bool,
    worker: String,
}

impl Filming {
    /// What the `recordVideo` option asks for.
    pub fn from_option(world: &World, option: &Value, viewport: &Value) -> Flow<Self> {
        const LONGEST: f64 = 800.0;
        if let Some(name) = ["show", "showActions"].iter().find(|name| !option.field(name).is_nothing()) {
            return Err(Stop::gap(format_args!("the option \"recordVideo.{name}\"")));
        }
        let sides = |of: &Value| of.field("width").as_number().zip(of.field("height").as_number());
        let (width, height) = sides(&option.field("size")).unwrap_or_else(|| {
            let Some((width, height)) = sides(viewport) else { return (LONGEST, 450.0) };
            let scale = (LONGEST / width.max(height)).min(1.0);
            ((width * scale).floor(), (height * scale).floor())
        });
        let folder = option.field("dir").as_text().map_or_else(|| downloads_of(world), |folder| world.directory.join(&**folder));
        let fps = option.field("fps").as_number();
        Ok(Self {
            folder,
            width,
            height,
            fps,
            is_of_test: option.field("isOfTest").is_true(),
            worker: world.line.worker.to_string(),
        })
    }

    pub fn is_of_test(&self) -> bool {
        self.is_of_test
    }

    pub fn request(&self) -> serde_json::Value {
        json!({ "width": self.width as u64, "height": self.height as u64, "fps": self.fps })
    }

    pub fn video(&self, context: &Weak<Context>, page: u64) -> Rc<Video> {
        let session = context.upgrade().map(|context| context.session()).unwrap_or_default();
        let name = format!("{}-{}-{session}-{page}.webm", std::process::id(), self.worker);
        Rc::new(Video {
            context: Weak::clone(context),
            page,
            path: self.folder.join(name),
            began: Cell::new(Instant::now()),
            is_over: Cell::default(),
            ended: Notify::new(),
            saved: OnceCell::new(),
            place: std::cell::OnceCell::new(),
        })
    }
}

/// `page.video()`
pub struct Video {
    context: Weak<Context>,
    page: u64,
    path: PathBuf,
    /// When its first picture was taken, once it is saved.
    began: Cell<Instant>,
    /// Whether the page is closed.
    is_over: Cell<bool>,
    ended: Notify,
    saved: OnceCell<Result<(), String>>,
    /// Where it belongs among what the test leaves behind.
    place: std::cell::OnceCell<PathBuf>,
}

impl Video {
    pub fn is_of(&self, page: u64) -> bool {
        self.page == page
    }

    pub fn end(&self) {
        self.is_over.set(true);
        self.ended.notify_waiters();
    }

    /// Writes it down, unless that is done.
    pub async fn save(&self, world: &World) -> Result<(), String> {
        let save = || self.write(world, json!({ "page": self.page, "path": self.path }));
        self.saved.get_or_init(save).await.clone()
    }

    async fn write(&self, world: &World, asked: serde_json::Value) -> Result<(), String> {
        let Some(context) = self.context.upgrade() else { return Err("the browser context is gone".to_owned()) };
        let began = context.ask(world, "save_film", &asked).await;
        let began: f64 = began.and_then(|began| parsed(began.as_ref())).map_err(|error| error.message)?;
        let ago = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() - began;
        let began = Duration::try_from_secs_f64(ago).ok().and_then(|ago| Instant::now().checked_sub(ago));
        self.began.set(began.unwrap_or_else(|| self.began.get()));
        Ok(())
    }

    fn place(&self, test: &RunningTest) -> PathBuf {
        self.place.get().cloned().unwrap_or_else(|| next_video(test).with_extension("webm"))
    }

    fn attach(&self, test: &RunningTest, path: PathBuf) {
        attach_video(test, "video/webm", &path, self.began.get());
        if self.place.set(path).is_ok() {
            test.artifacts.videos.set(test.artifacts.videos.get() + 1);
        }
    }

    /// Writes what there is of it to `to`, and goes on.
    async fn save_so_far(&self, world: &World, to: &Path) -> Result<(), String> {
        if self.saved.initialized() {
            return self.copy(to).map_err(|error| error.to_string());
        }
        self.write(world, json!({ "page": self.page, "path": to, "stays": true })).await
    }

    /// Its file, once there is one.
    async fn file(&self, world: &World, method: &str) -> Flow<&Path> {
        loop {
            let ended = self.ended.notified();
            if self.is_over.get() {
                break;
            }
            ended.await;
        }
        self.save(world).await.map_err(|problem| Stop::error(format!("video.{method}: {problem}")))?;
        Ok(&self.path)
    }

    fn copy(&self, to: &Path) -> std::io::Result<()> {
        to.parent().map_or(Ok(()), fs::create_dir_all)?;
        fs::copy(&self.path, to).map(drop)
    }

    fn forget(&self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Host for Video {
    fn kind(&self) -> &'static str {
        "video"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            match &*method {
                "path" => return Ok(self.path.display().to_string().into()),
                "saveAs" => {
                    let to = argument(&arguments, 0).to_text();
                    let work = async {
                        self.file(&world, "saveAs").await?;
                        let to = world.directory.join(&*to);
                        self.copy(&to)
                            .map_err(|error| Stop::error(format!("video.saveAs: cannot write {}: {error}", to.display())))
                    };
                    record(&world, || format!("video.saveAs('{to}')"), "call", work).await?;
                }
                "delete" => {
                    self.file(&world, "delete").await?;
                    self.forget();
                }
                _ => return Err(Stop::gap(format_args!("video.{method}()"))),
            }
            Ok(Value::Undefined)
        })
    }
}
