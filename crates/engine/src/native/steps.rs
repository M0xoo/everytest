//! The running test: its timeline, its deadline, and what went wrong so far.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use tokio::{
    sync::Notify,
    task::JoinHandle,
    time::{Instant, sleep_until},
};

use super::{
    World,
    artifacts::Artifacts,
    browser::{Context, Page},
    plugin::Connection,
    tracing,
    value::{Flow, Stop, Value},
};
use crate::worker::Step;

tokio::task_local! {
    /// The steps that whatever runs right now adds to.
    static STEPS: Rc<Timeline>;
}

#[derive(Default)]
pub struct Timeline {
    entries: RefCell<Vec<Rc<Entry>>>,
    /// The number of the step they are parts of, or 0.
    call: u64,
}

struct Entry {
    title: String,
    kind: &'static str,
    start: f64,
    /// Unknown for one that was given up on.
    duration: Cell<Option<f64>>,
    error: RefCell<Option<String>>,
    is_kept: Cell<bool>,
    steps: Rc<Timeline>,
}

impl Timeline {
    pub fn steps(&self) -> Vec<Step> {
        let entries = self.entries.borrow();
        let steps = entries.iter().map(|entry| Step {
            title: entry.title.clone(),
            kind: entry.kind.to_owned(),
            start: entry.start,
            duration: entry.duration.get().unwrap_or_default(),
            unfinished: entry.duration.get().is_none(),
            error: entry.error.borrow().clone(),
            kept: entry.is_kept.get(),
            steps: entry.steps.steps(),
        });
        steps.collect()
    }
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

/// Records `work` in the timeline of the running test, below the step it happens in.
pub async fn record<T>(
    world: &World,
    title: impl FnOnce() -> String,
    kind: &'static str,
    work: impl Future<Output = Flow<T>>,
) -> Flow<T> {
    let Some(test) = world.test() else { return work.await };
    let call = world.tracers.next_call();
    let entry = Rc::new(Entry {
        title: title(),
        kind,
        start: tenths(test.started.elapsed()),
        duration: Cell::default(),
        error: RefCell::default(),
        is_kept: Cell::default(),
        steps: Rc::new(Timeline { call, ..Timeline::default() }),
    });
    let above = STEPS.try_with(Rc::clone).unwrap_or_else(|_| Rc::clone(&test.timeline));
    above.entries.borrow_mut().push(Rc::clone(&entry));
    let place = world.calling.borrow().clone();
    world.tracers.begin(&tracing::Step { call, parent: above.call, title: &entry.title, kind, place });
    let is_replaying = || world.journal.borrow().as_ref().is_some_and(|journal| journal.is_replaying());
    let was_replaying = is_replaying();
    let began = Instant::now();
    let outcome = STEPS.scope(Rc::clone(&entry.steps), work).await;
    entry.duration.set(Some(tenths(began.elapsed())));
    entry.is_kept.set(was_replaying && is_replaying());
    if let Err(stop @ Stop::Thrown(_)) = &outcome {
        *entry.error.borrow_mut() = stop.message().lines().next().map(ToOwned::to_owned);
    }
    world.tracers.end(world, call, outcome.as_ref().err()).await;
    outcome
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

/// How long something may take to be ready for a test.
const LONGEST_OPENING: Duration = Duration::from_secs(600);

/// Its time is not the test's; where several overlap, it counts once.
struct Opening<'a>(&'a RunningTest);

impl<'a> Opening<'a> {
    fn begin(test: &'a RunningTest) -> Self {
        let (count, since) = test.openings.get();
        test.openings.set((count + 1, since.or_else(|| Some(Instant::now()))));
        test.changed.notify_waiters();
        Self(test)
    }
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        let test = self.0;
        let (count, since) = test.openings.get();
        test.openings.set((count - 1, since.filter(|_| count > 1)));
        if let (1, Some(since)) = (count, since) {
            test.uncounted.set(test.uncounted.get() + since.elapsed());
        }
        test.changed.notify_waiters();
    }
}

pub struct RunningTest {
    pub info: Value,
    pub timeline: Rc<Timeline>,
    pub started: Instant,
    limit: Cell<Duration>,
    uncounted: Cell<Duration>,
    /// How much goes on that does not count, and since when.
    openings: Cell<(u32, Option<Instant>)>,
    changed: Notify,
    given_up: RefCell<Option<Stop>>,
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
    pub artifacts: Artifacts,
}

impl RunningTest {
    pub fn new(info: Value, limit: Duration) -> Rc<Self> {
        Rc::new(Self {
            info,
            timeline: Rc::default(),
            started: Instant::now(),
            limit: Cell::new(limit),
            uncounted: Cell::default(),
            openings: Cell::default(),
            changed: Notify::new(),
            given_up: RefCell::default(),
            soft_errors: RefCell::default(),
            should_fail: Cell::default(),
            snapshots: Cell::default(),
            is_final: Cell::default(),
            contexts: RefCell::default(),
            connections: RefCell::default(),
            last_call: RefCell::default(),
            artifacts: Artifacts::default(),
        })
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

    pub fn limit(&self) -> Duration {
        self.limit.get()
    }

    /// Counts from the beginning of the test. Zero is no limit.
    pub fn set_limit(&self, limit: Duration) {
        self.limit.set(limit);
        self.tell("timeout", (limit.as_secs_f64() * 1000.0).into());
        self.changed.notify_waiters();
    }

    /// Gives what cleans up its own time. The test still says how long it had itself.
    pub fn allow_clean_up(&self, time: Duration) {
        self.limit.set(self.started.elapsed().saturating_sub(self.uncounted.get()) + time);
        self.changed.notify_waiters();
    }

    fn deadline(&self) -> Option<Instant> {
        let since = self.openings.get().1.map_or(self.started, |since| since + LONGEST_OPENING);
        let counted = || self.started + self.limit.get() + self.uncounted.get();
        (!self.limit.get().is_zero()).then(|| counted().max(since))
    }

    /// Waits for something to be ready: a device that others use, or a browser that starts, says nothing about the test.
    pub async fn uncounted<T>(&self, opening: impl Future<Output = T>) -> T {
        let _opening = Opening::begin(self);
        opening.await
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
                        return Stop::error(format!("Test timeout of {}ms exceeded.", self.limit.get().as_millis()));
                    }
                },
            }
        }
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

    #[tokio::test]
    async fn openings_that_overlap_are_left_out_of_the_time_of_a_test_once() {
        let test = RunningTest::new(Value::default(), LIMIT);
        tokio::join!(test.uncounted(sleep(LIMIT * 2)), test.uncounted(sleep(LIMIT * 3)));
        let left = test.left().unwrap();
        assert!(left > LIMIT / 2 && left <= LIMIT, "{left:?}");
    }

    #[tokio::test]
    async fn a_test_ends_at_its_limit_after_an_opening_that_was_given_up() {
        let test = RunningTest::new(Value::default(), LIMIT);
        assert!(tokio::time::timeout(LIMIT * 2, test.uncounted(test.over())).await.is_err());
        let began = Instant::now();
        assert_eq!(test.over().await.message(), "Test timeout of 200ms exceeded.");
        assert!(began.elapsed() < LIMIT * 10);
    }
}
