//! The running test: its timeline, its deadline, and what went wrong so far.

use std::{
    cell::{Cell, RefCell},
    future::poll_fn,
    pin::{Pin, pin},
    rc::Rc,
    time::Duration,
};

use everytest_language::Name;
use everytest_protocol::{Method, Phase, Typed, phase};
use tokio::{
    sync::Notify,
    task::JoinHandle,
    time::{Instant, sleep_until},
};

use super::{
    World,
    artifacts::Artifacts,
    browser::{Context, Page},
    glance, hint,
    plugin::Connection,
    tracing,
    value::{Flow, Place, Stop, Value},
};
use crate::{
    Event,
    output::Console,
    secrets::without_passwords,
    worker::{Location, Step, is_unanswered},
};

tokio::task_local! {
    /// The steps that whatever runs right now adds to.
    static STEPS: Rc<Timeline>;
}

pub struct Timeline {
    /// When the test began.
    began: Instant,
    entries: RefCell<Vec<Rc<Entry>>>,
    /// What the time went on that no step inside of this one took.
    phases: RefCell<Vec<Phase>>,
    /// The number of the step they are parts of, or 0.
    call: u64,
    /// Whether that is a call, or a part of one.
    is_in_call: bool,
}

struct Entry {
    title: String,
    kind: &'static str,
    place: Option<Place>,
    start: f64,
    /// Unknown for one that was given up on.
    duration: Cell<Option<f64>>,
    error: RefCell<Option<String>>,
    is_kept: Cell<bool>,
    steps: Rc<Timeline>,
}

impl Timeline {
    /// Whether what it is of did steps of its own.
    pub fn has_steps(&self) -> bool {
        !self.entries.borrow().is_empty()
    }

    fn new(began: Instant, call: u64, is_in_call: bool) -> Rc<Self> {
        Rc::new(Self { began, entries: RefCell::default(), phases: RefCell::default(), call, is_in_call })
    }

    pub fn phases(&self) -> Vec<Phase> {
        self.phases.borrow().clone()
    }

    fn note(&self, kind: &str, detail: Option<String>, began: Instant, time: Duration) {
        let at = tenths(began.saturating_duration_since(self.began));
        let phase = Phase { kind: kind.to_owned(), at, ms: tenths(time), detail };
        if phase.ms > 0.0 {
            self.phases.borrow_mut().push(phase);
        }
    }

    pub fn steps(&self) -> Vec<Step> {
        let entries = self.entries.borrow();
        let steps = entries.iter().map(|entry| Step {
            title: entry.title.clone(),
            kind: entry.kind.to_owned(),
            location: entry.place.as_ref().map(location),
            start: entry.start,
            duration: entry.duration.get().unwrap_or_default(),
            unfinished: entry.duration.get().is_none(),
            error: entry.error.borrow().clone(),
            kept: entry.is_kept.get(),
            phases: entry.steps.phases(),
            steps: entry.steps.steps(),
        });
        steps.collect()
    }
}

fn location(place: &Place) -> Location {
    Location { file: place.file.to_path_buf(), line: place.position.line, column: place.position.column }
}

/// Where what happens right now is noted, if a test is running.
fn here(world: &World) -> Option<Rc<Timeline>> {
    STEPS.try_with(Rc::clone).ok().or_else(|| Some(Rc::clone(&world.test()?.timeline)))
}

/// Does `work`, whose time goes on `kind`, one of [`phase`]. What is noted inside of it is more exact and counts instead.
pub async fn spend<T>(world: &World, kind: &str, detail: Option<&str>, work: impl Future<Output = T>) -> T {
    struct OnEnd<'a> {
        timeline: Option<Rc<Timeline>>,
        kind: &'a str,
        detail: Option<&'a str>,
        began: Instant,
    }
    impl Drop for OnEnd<'_> {
        fn drop(&mut self) {
            if let Some(timeline) = &self.timeline {
                timeline.note(self.kind, self.detail.map(ToOwned::to_owned), self.began, self.began.elapsed());
            }
        }
    }
    // Also noted when it is given up on.
    let _noted = OnEnd { timeline: here(world), kind, detail, began: Instant::now() };
    work.await
}

/// The pauses between the tries of a check. What they went on is known when it is over.
pub struct Pauses {
    timeline: Option<Rc<Timeline>>,
    taken: Vec<(Instant, Duration)>,
    pub came_true: bool,
}

impl Pauses {
    pub fn new(world: &World) -> Self {
        Self { timeline: here(world), taken: Vec::new(), came_true: false }
    }

    pub fn begin(&mut self, pause: Duration) {
        self.taken.push((Instant::now(), pause));
    }
}

impl Drop for Pauses {
    fn drop(&mut self) {
        let Some(timeline) = &self.timeline else { return };
        let last = self.taken.len().saturating_sub(1);
        for (at, (began, pause)) in self.taken.iter().enumerate() {
            let (kind, detail) = if !self.came_true {
                (phase::LIMIT, Some(phase::CONDITION.to_owned()))
            } else if at == last {
                // It came true at some time during this one.
                (phase::NOTICE, None)
            } else {
                (phase::CONDITION, None)
            };
            timeline.note(kind, detail, *began, (*pause).min(began.elapsed()));
        }
    }
}

/// Does `work` at the same time as what a test does, whose time does not go on it.
pub async fn aside<T>(work: impl Future<Output = T>) -> T {
    STEPS.scope(Timeline::new(Instant::now(), 0, false), work).await
}

/// Notes what a time that is over went on.
pub fn note(world: &World, kind: &str, began: Instant) {
    if let Some(timeline) = here(world) {
        timeline.note(kind, None, began, began.elapsed());
    }
}

/// Notes what a plugin says that its answer took.
pub fn note_answer(world: &World, method: Method, began: Instant, phases: Vec<Phase>) {
    let Some(timeline) = here(world) else { return };
    let total = began.elapsed();
    if phases.is_empty() {
        return timeline.note(method.phase(), None, began, total);
    }
    let start = tenths(began.saturating_duration_since(timeline.began));
    timeline.phases.borrow_mut().extend(placed(phases, start, tenths(total)));
    // Last, as the first of two that are the same counts.
    timeline.note(phase::ENGINE, None, began, total);
}

/// Where the phases of an answer belong that was asked for at `start` and took `total`.
fn placed(phases: Vec<Phase>, start: f64, total: f64) -> impl Iterator<Item = Phase> {
    // The plugin has a clock of its own. The way there takes about as long as the way back.
    let taken = phases.iter().map(|phase| phase.at + phase.ms).fold(0.0, f64::max);
    let asked = start + ((total - taken) / 2.0).max(0.0);
    let round = |time: f64| (time * 10.0).round() / 10.0;
    // By that clock it can take longer than the answer did, and of two phases that begin together the shorter one counts.
    let fit = move |phase: &Phase| round(phase.ms.min(total - phase.at).max(0.0));
    phases.into_iter().map(move |phase| Phase { at: round(asked + phase.at), ms: fit(&phase), ..phase })
}

/// The number of the step that is going on.
pub fn current() -> Option<u64> {
    STEPS.try_with(|steps| steps.call).ok().filter(|call| *call != 0)
}

/// Runs `work` alongside the test, as a part of the step it was begun in.
pub fn spawn<F: Future<Output: 'static> + 'static>(work: F) -> JoinHandle<F::Output> {
    match STEPS.try_with(Rc::clone) {
        Ok(steps) => tokio::task::spawn_local(STEPS.scope(steps, work)),
        Err(_) => tokio::task::spawn_local(work),
    }
}

/// What a step types, which nobody gets to see before it is known to be no password.
pub struct Typing {
    text: String,
    /// The title of the step without it.
    title: String,
    console: Console,
    /// Unknown until the plugin says where it went.
    is_secret: Cell<Option<bool>>,
}

impl Typing {
    pub fn new(world: &World, text: &str, title: String) -> Self {
        Self { text: text.to_owned(), title, console: world.console.clone(), is_secret: Cell::default() }
    }

    /// Hides `title`, which has the text in it. The step may never end, and a report still says it.
    fn hide(&self, title: &str) {
        self.console.mask().hide(title, &self.title, Some(&self.text));
    }

    /// Settles that once the step has ended. Where the text was to go stays unknown when that failed.
    fn settle(&self, title: &str, is_done: bool) {
        if self.is_secret.get().is_none() && is_done {
            self.went(&self.text, &Typed { is_secret: true });
        }
        if let Some(is_secret) = self.is_secret.get() {
            self.console.mask().know(title, is_secret);
        }
    }

    /// Whether everybody may see `title`, which the plugin may have said before the step failed.
    fn is_plain(&self, title: &str) -> bool {
        self.is_secret.get() != Some(true) && !self.console.mask().hides(title)
    }

    /// Takes in what the plugin said about where `text`, all of it or a part, went.
    pub fn went(&self, text: &str, typed: &Typed) {
        if typed.is_secret {
            self.console.mask().add(text);
        }
        self.is_secret.set(Some(typed.is_secret || self.is_secret.get() == Some(true)));
    }
}

/// Records `work` in the timeline of the running test, below the step it happens in.
pub fn record<T>(
    world: &World,
    title: impl FnOnce() -> String,
    kind: &'static str,
    work: impl Future<Output = Flow<T>>,
) -> impl Future<Output = Flow<T>> {
    record_typing(world, title, kind, None, work)
}

/// The same for a step that types.
pub fn record_typing<T>(
    world: &World,
    title: impl FnOnce() -> String,
    kind: &'static str,
    typing: Option<&Typing>,
    work: impl Future<Output = Flow<T>>,
) -> impl Future<Output = Flow<T>> {
    // It can take kilobytes, and each function it is handed on to would copy it.
    record_boxed(world, title, kind, typing, Box::pin(work))
}

async fn record_boxed<T>(
    world: &World,
    title: impl FnOnce() -> String,
    kind: &'static str,
    typing: Option<&Typing>,
    work: Pin<Box<impl Future<Output = Flow<T>>>>,
) -> Flow<T> {
    let Some(test) = world.test() else {
        let Some(typing) = typing else { return work.await };
        let title = title();
        typing.hide(&title);
        let outcome = work.await;
        typing.settle(&title, outcome.is_ok());
        return outcome;
    };
    let place = world.calling.borrow().clone();
    let above = STEPS.try_with(Rc::clone).unwrap_or_else(|_| Rc::clone(&test.timeline));
    let is_call = kind == "call";
    if is_call && !above.is_in_call && !test.goes_on.get() {
        pause(world, &test, place.as_ref()).await;
    }
    let call = world.tracers.next_call();
    let entry = Rc::new(Entry {
        title: without_passwords(&title()).into_owned(),
        kind,
        place: place.clone(),
        start: tenths(test.started.elapsed()),
        duration: Cell::default(),
        error: RefCell::default(),
        is_kept: Cell::default(),
        steps: Timeline::new(test.started, call, above.is_in_call || is_call),
    });
    above.entries.borrow_mut().push(Rc::clone(&entry));
    if let Some(typing) = typing {
        typing.hide(&entry.title);
    }
    world.console.happened(|| Event::StepBegan {
        test: test.id.clone(),
        step: call,
        parent: above.call,
        title: typing.map_or(&entry.title, |typing| &typing.title).clone(),
        kind: kind.to_owned(),
        start: entry.start,
        file: place.as_ref().map(|place| place.file.to_path_buf()),
        line: place.as_ref().map(|place| place.position.line),
    });
    world.tracers.begin(&tracing::Step { call, parent: above.call, title: &entry.title, kind, place });
    let was_replaying = world.journal.borrow().as_ref().is_some_and(|journal| journal.is_replaying());
    let began = Instant::now();
    // It can be large and holds the steps inside it, so it stays in one place: a copy for each way to wait doubles at each level.
    let mut work = pin!(STEPS.scope(Rc::clone(&entry.steps), work));
    let work = async {
        if world.console.wants_hints() {
            Box::pin(hint::during(world, &test, call, &entry.steps, work.as_mut())).await
        } else {
            work.as_mut().await
        }
    };
    let is_followed = world.console.is_followed();
    let outcome = if is_followed && above.call == 0 { glance::during(world, &test, work).await } else { work.await };
    entry.duration.set(Some(tenths(began.elapsed())));
    // After the last kept call nothing is left to replay, but nothing real has happened either.
    let is_live = || world.journal.borrow().as_ref().is_none_or(|journal| journal.is_live());
    entry.is_kept.set(was_replaying && !is_live());
    if let Err(stop @ Stop::Thrown(_)) = &outcome {
        *entry.error.borrow_mut() = stop.message().lines().next().map(ToOwned::to_owned);
    }
    if let Some(typing) = typing {
        typing.settle(&entry.title, outcome.is_ok());
    }
    let is_plain = typing.is_some_and(|typing| typing.is_plain(&entry.title));
    world.console.happened(|| Event::StepEnded {
        test: test.id.clone(),
        step: call,
        duration: entry.duration.get().unwrap_or_default(),
        title: is_plain.then(|| entry.title.clone()),
        error: entry.error.borrow().clone(),
        kept: entry.is_kept.get(),
    });
    if is_followed && entry.steps.entries.borrow().is_empty() && is_live() {
        spend(world, phase::EVIDENCE, None, glance::take(world, &test)).await;
    }
    let note = is_unanswered(&entry.steps.phases()).then_some(phase::UNANSWERED);
    spend(world, phase::EVIDENCE, None, world.tracers.end(world, call, outcome.as_ref().err(), note)).await;
    outcome
}

/// Waits until somebody at the terminal says to go on, if they want to go step by step.
async fn pause(world: &World, test: &RunningTest, place: Option<&Place>) {
    if let Some(place) = place.filter(|_| world.console.is_debugged()) {
        test.goes_on.set(world.console.pause(&place.file, place.position.line).await);
    }
}

/// `page.pause()`, which stops a test that goes on by itself too.
pub async fn stop_here(world: &World) {
    let place = world.calling.borrow().clone();
    if let Some(test) = world.test() {
        pause(world, &test, place.as_ref()).await;
    }
}

/// Milliseconds with one digit after the point.
pub fn tenths(time: Duration) -> f64 {
    (time.as_secs_f64() * 10_000.0).round() / 10.0
}

/// The page a test used last, and what it was looking for there.
#[derive(Clone)]
pub struct LastCall {
    pub page: Rc<Page>,
    pub target: Option<serde_json::Value>,
}

/// What a test waits for right now.
#[derive(Clone)]
pub struct Waiting {
    pub page: Rc<Page>,
    pub action: String,
    pub target: Option<serde_json::Value>,
}

/// The requests of a test's pages.
struct Traffic {
    open: Cell<usize>,
    /// When one began or ended last.
    last: Cell<Instant>,
}

/// A fixture with time of its own, for which the test's clock stands still.
struct Slot {
    name: Name,
    began: Instant,
    limit: Duration,
}

/// Lets the clock go on that ran before, however the fixture ends.
struct Turn<'a> {
    test: &'a RunningTest,
    began: Instant,
    before: Option<Slot>,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let spent = self.began.elapsed();
        let mut before = self.before.take();
        match &mut before {
            Some(slot) => slot.began += spent,
            None => self.test.apart.set(self.test.apart.get() + spent),
        }
        self.test.slot.replace(before);
        self.test.has_changed();
    }
}

/// The limit of something that is not a test.
pub struct Limit {
    began: Instant,
    time: Cell<Duration>,
    exceeded: Box<dyn Fn(Duration) -> String>,
}

/// Does `work` for as long as `time`, which `test.setTimeout()` can change meanwhile. Zero is no limit.
pub async fn within<T>(
    world: &World,
    time: Duration,
    exceeded: impl Fn(Duration) -> String + 'static,
    work: impl Future<Output = Flow<T>>,
) -> Flow<T> {
    const FOR_EVER: Duration = Duration::from_secs(24 * 60 * 60);
    let limit = Rc::new(Limit { began: Instant::now(), time: Cell::new(time), exceeded: Box::new(exceeded) });
    let before = world.limit.replace(Some(Rc::clone(&limit)));
    limit.set(world, time);
    let mut work = pin!(work);
    let outcome = loop {
        let time = limit.time.get();
        let until = limit.began + if time.is_zero() { FOR_EVER } else { time };
        tokio::select! {
            biased;
            outcome = &mut work => break outcome,
            () = sleep_until(until) => {
                if limit.time.get() == time && !time.is_zero() {
                    break Err(Stop::error(format!("{}.", (limit.exceeded)(time))));
                }
            }
        }
    };
    *world.limit.borrow_mut() = before;
    world.line.doing("Cleaning up".to_owned(), None);
    outcome
}

impl Limit {
    pub fn set(&self, world: &World, time: Duration) {
        self.time.set(time);
        let left = (!time.is_zero()).then(|| time.saturating_sub(self.began.elapsed()));
        world.line.doing(left.map(|_| (self.exceeded)(time)).unwrap_or_default(), left);
    }
}

/// Hears which limit holds from now on, and what is left of it. `None` is no limit.
type Told = Box<dyn Fn(String, Option<Duration>)>;

pub struct RunningTest {
    /// What Playwright calls it.
    pub id: String,
    pub info: Value,
    pub timeline: Rc<Timeline>,
    pub started: Instant,
    /// When its clock began: with the test, and once more for what cleans up.
    began: Cell<Instant>,
    limit: Cell<Duration>,
    /// Whether nothing has a limit, as somebody goes through it step by step.
    is_debugged: bool,
    /// Whether they let it go on by itself.
    goes_on: Cell<bool>,
    is_cleaning_up: Cell<bool>,
    told: Told,
    slot: RefCell<Option<Slot>>,
    /// What the fixtures with time of their own took.
    apart: Cell<Duration>,
    changed: Notify,
    given_up: RefCell<Option<Stop>>,
    /// Says that the test's time ended while it was waiting for something.
    out_of_time: RefCell<Option<Stop>>,
    /// The fixture that is being set up for it.
    pub setting_up: RefCell<Option<Name>>,
    pub soft_errors: RefCell<Vec<Stop>>,
    pub should_fail: Cell<bool>,
    /// How many snapshots without a name it compared with.
    pub snapshots: Cell<u32>,
    /// Trying again would say nothing.
    pub is_final: Cell<bool>,
    pub contexts: RefCell<Vec<Rc<Context>>>,
    /// The fixtures of plugins it has used.
    pub connections: RefCell<Vec<Rc<Connection>>>,
    pub last_call: RefCell<Option<LastCall>>,
    pub waiting: RefCell<Option<Waiting>>,
    traffic: Traffic,
    pub artifacts: Artifacts,
    /// What stands for the last picture that those who watch got.
    pub glanced: Cell<u64>,
    /// Why there is no last picture of its failure.
    pub lacks_picture: Cell<Option<&'static str>>,
}

impl RunningTest {
    pub fn new(info: Value, limit: Duration, is_debugged: bool, told: impl Fn(String, Option<Duration>) + 'static) -> Rc<Self> {
        let started = Instant::now();
        let running = Rc::new(Self {
            id: info.field("testId").to_text().to_string(),
            info,
            timeline: Timeline::new(started, 0, false),
            started,
            began: Cell::new(started),
            limit: Cell::new(limit),
            is_debugged,
            goes_on: Cell::default(),
            is_cleaning_up: Cell::default(),
            told: Box::new(told),
            slot: RefCell::default(),
            apart: Cell::default(),
            changed: Notify::new(),
            given_up: RefCell::default(),
            out_of_time: RefCell::default(),
            setting_up: RefCell::default(),
            soft_errors: RefCell::default(),
            should_fail: Cell::default(),
            snapshots: Cell::default(),
            is_final: Cell::default(),
            contexts: RefCell::default(),
            connections: RefCell::default(),
            last_call: RefCell::default(),
            waiting: RefCell::default(),
            traffic: Traffic { open: Cell::default(), last: Cell::new(started) },
            artifacts: Artifacts::default(),
            glanced: Cell::default(),
            lacks_picture: Cell::default(),
        });
        running.has_changed();
        running
    }

    /// The clock is another one now, or something else had the word.
    pub fn has_changed(&self) {
        let left = self.deadline().map(|deadline| deadline.saturating_duration_since(Instant::now()));
        (self.told)(left.map(|_| self.exceeded()).unwrap_or_default(), left);
        self.changed.notify_waiters();
    }

    /// Changes what `test.info()` says.
    pub fn tell(&self, name: &str, value: Value) {
        if let Value::Object(info) = &self.info {
            info.fields.borrow_mut().insert(name.into(), value);
        }
    }

    /// Adds to a list of `test.info()`.
    pub fn add(&self, name: &str, item: Value) {
        if let Value::List(items) = self.info.field(name) {
            items.borrow_mut().push(item);
        }
    }

    /// Milliseconds since the test began.
    pub fn elapsed(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    /// Takes in that a request of a page began or ended.
    pub fn requested(&self, is_over: bool) {
        let open = self.traffic.open.get();
        self.traffic.open.set(if is_over { open.saturating_sub(1) } else { open + 1 });
        self.traffic.last.set(Instant::now());
    }

    /// Whether no request is open, and none was for this long.
    pub fn is_quiet_for(&self, time: Duration) -> bool {
        self.traffic.open.get() == 0 && self.traffic.last.get().elapsed() >= time
    }

    pub fn limit(&self) -> Duration {
        self.limit.get()
    }

    /// Counts from the beginning of the test, or of the fixture that has time of its own. Zero is no limit.
    pub fn set_limit(&self, limit: Duration) {
        if let Some(slot) = &mut *self.slot.borrow_mut() {
            slot.limit = limit;
        } else {
            self.limit.set(limit);
            self.tell("timeout", (limit.as_secs_f64() * 1000.0).into());
        }
        self.has_changed();
    }

    /// Gives what cleans up its own time, whatever came before. The test still says how long it had itself.
    pub fn allow_clean_up(&self, time: Duration) {
        self.is_cleaning_up.set(true);
        self.began.set(Instant::now());
        self.apart.take();
        self.limit.set(time);
        self.given_up.take();
        self.has_changed();
    }

    fn deadline(&self) -> Option<Instant> {
        let (began, limit) = match &*self.slot.borrow() {
            Some(slot) => (slot.began, slot.limit),
            None => (self.began.get() + self.apart.get(), self.limit.get()),
        };
        (!limit.is_zero() && !self.is_debugged).then(|| began + limit)
    }

    /// Gives the fixture `name` `limit` of its own, which is not the test's time. Zero is no limit.
    pub async fn apart<T>(&self, name: Name, limit: Duration, work: impl Future<Output = T>) -> T {
        let began = Instant::now();
        let before = self.slot.replace(Some(Slot { name, began, limit }));
        let _turn = Turn { test: self, began, before };
        self.has_changed();
        work.await
    }

    /// Stops waiting for the test.
    pub fn give_up(&self, stop: Stop) {
        self.given_up.borrow_mut().get_or_insert(stop);
        self.changed.notify_waiters();
    }

    /// Ends once the test may not go on, with the reason.
    pub async fn over(&self) -> Stop {
        /// Calls give up at the deadline and say what they waited for, so they may speak first.
        const GRACE: Duration = Duration::from_millis(100);
        loop {
            let changed = self.changed.notified();
            if let Some(stop) = &*self.given_up.borrow() {
                return stop.clone();
            }
            match self.deadline() {
                None => changed.await,
                Some(deadline) => tokio::select! {
                    () = changed => {}
                    () = sleep_until(deadline + GRACE) => {
                        return self.time_is_up();
                    }
                },
            }
        }
    }

    fn time_is_up(&self) -> Stop {
        let mut out_of_time = self.out_of_time.borrow_mut();
        out_of_time.get_or_insert_with(|| Stop::error(format!("{}.", self.exceeded()))).clone()
    }

    fn exceeded(&self) -> String {
        if let Some(Slot { name, limit, .. }) = &*self.slot.borrow() {
            return format!("Fixture \"{name}\" timeout of {}ms exceeded during setup", limit.as_millis());
        }
        let during = match &*self.setting_up.borrow() {
            Some(name) => format!(" while setting up \"{name}\""),
            None if self.is_cleaning_up.get() => " while cleaning up".to_owned(),
            None => String::new(),
        };
        format!("Test timeout of {}ms exceeded{during}", self.limit.get().as_millis())
    }

    /// Does `work`, and notices when the test's time ends while it waits. One that is late without having waited is not
    /// out of time, as in Playwright, and neither is one that `is_looping`.
    pub async fn watch<T>(&self, work: impl Future<Output = T>, is_looping: &Cell<bool>) -> T {
        // One that was given up in a loop left it set.
        is_looping.set(false);
        let mut work = pin!(work);
        poll_fn(|context| {
            if !is_looping.get() && self.deadline().is_some_and(|deadline| deadline <= Instant::now()) {
                self.time_is_up();
            }
            work.as_mut().poll(context)
        })
        .await
    }

    /// Why the test is out of time, if it is.
    pub fn take_out_of_time(&self) -> Option<Stop> {
        self.out_of_time.take()
    }

    /// What is left of the test's time.
    pub fn left(&self) -> Option<Duration> {
        self.deadline().map(|deadline| deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(1)))
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::sleep;

    use super::*;

    const LIMIT: Duration = Duration::from_millis(200);

    #[test]
    fn what_a_plugin_says_fits_into_its_answer() {
        let of = |ms: f64, total: f64| {
            let said = vec![Phase { kind: "request".into(), at: 0.0, ms, detail: None }];
            placed(said, 0.1, total).map(|phase| (phase.at, phase.ms)).collect::<Vec<_>>()
        };
        assert_eq!(of(500.0, 499.9), [(0.1, 499.9)]);
        assert_eq!(of(500.0, 502.0), [(1.1, 500.0)]);
    }

    #[tokio::test]
    async fn fixtures_with_time_of_their_own_take_none_of_the_test() {
        let test = RunningTest::new(Value::default(), LIMIT, false, |_, _| {});
        let inner = test.apart("inner".into(), Duration::ZERO, sleep(LIMIT * 3));
        let outer = async {
            inner.await;
            let left = test.left().unwrap();
            assert!(left > LIMIT / 2 && left <= LIMIT, "{left:?}");
        };
        test.apart("outer".into(), LIMIT, outer).await;
        let left = test.left().unwrap();
        assert!(left > LIMIT / 2 && left <= LIMIT, "{left:?}");
    }

    #[tokio::test]
    async fn a_fixture_ends_at_its_own_limit_and_the_test_at_the_rest_of_its() {
        let test = RunningTest::new(Value::default(), LIMIT * 2, false, |_, _| {});
        let stop = tokio::select! {
            stop = test.over() => stop,
            () = test.apart("slow".into(), LIMIT, std::future::pending()) => unreachable!(),
        };
        assert_eq!(stop.message(), "Fixture \"slow\" timeout of 200ms exceeded during setup.");
        test.take_out_of_time();
        assert_eq!(test.over().await.message(), "Test timeout of 400ms exceeded.");
    }
}
