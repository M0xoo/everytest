//! What a test did, so that a run after a fix can carry on from the step it stopped at.
//!
//! The test's function runs again from its first line, in the same worker and with the same pages. Everything it did
//! before answers from here at once; from the first step that is not kept on, it is real.

use std::{
    any::Any,
    cell::{Cell, RefCell},
    rc::Rc,
};

use serde_json::Value as Json;
use tokio::{sync::OnceCell, time::Instant};

use super::{World, browser::PagePlace, value::Local};

/// Calls that change nothing, so they are asked again rather than believed.
const READS: &[&str] = &[
    "content",
    "cookies",
    "expect",
    "read",
    "screenshot",
    "title",
    "types_secret",
    "url",
    "wait_for",
    "wait_for_function",
    "wait_for_load",
];

pub fn is_read(action: &str) -> bool {
    READS.contains(&action)
}

/// One thing a test did.
#[derive(Clone)]
pub struct Entry {
    key: String,
    is_read: bool,
    pub page: Option<PagePlace>,
    /// Milliseconds after a run from the start would have begun.
    pub start: f64,
    /// Nothing while it goes on.
    pub end: Option<f64>,
    outcome: Option<Rc<dyn Any>>,
    has_failed: bool,
    url: Option<String>,
}

/// What to do before the first call that is real.
type GoLive = Box<dyn FnOnce() -> Local<()>>;

pub struct Journal {
    pub entries: RefCell<Vec<Entry>>,
    pub diverged: Cell<bool>,
    /// The test handed out functions that are called when something happens, or changed what cannot be rebuilt.
    pub cannot_repeat: Cell<bool>,
    pub uses_plugins: Cell<bool>,
    kept: Vec<Entry>,
    next: Cell<usize>,
    began: Instant,
    /// The milliseconds that getting to the first real call took in earlier runs.
    saved: f64,
    /// How many entries came before the page last loaded a document.
    loaded_at: Cell<usize>,
    go_live: RefCell<Option<GoLive>>,
    is_live: OnceCell<()>,
    /// What the page had stored when it was last loaded, once something is about to change it.
    stored: RefCell<Option<Json>>,
    /// The entry that has to succeed for this run to be ahead of the one before.
    target: usize,
    pub is_ahead: Cell<bool>,
}

/// Where a new attempt can start.
pub struct Resume {
    pub keep: usize,
    /// The page to load anew, with what it had stored.
    pub page: Option<PagePlace>,
    pub stored: Option<Json>,
}

/// A call that does not match the one it is to repeat.
pub struct Diverged;

impl Journal {
    pub fn new(began: Instant) -> Rc<Self> {
        Rc::new(Self::with(began, Vec::new(), 0, 0.0, None, 0, None))
    }

    fn with(
        began: Instant,
        kept: Vec<Entry>,
        loaded_at: usize,
        saved: f64,
        stored: Option<Json>,
        target: usize,
        go_live: Option<GoLive>,
    ) -> Self {
        Self {
            entries: RefCell::default(),
            diverged: Cell::default(),
            cannot_repeat: Cell::default(),
            uses_plugins: Cell::default(),
            kept,
            next: Cell::default(),
            began,
            saved,
            loaded_at: Cell::new(loaded_at),
            go_live: RefCell::new(go_live),
            is_live: OnceCell::new(),
            stored: RefCell::new(stored),
            target,
            is_ahead: Cell::default(),
        }
    }

    /// A journal whose first entries are those of this one.
    pub fn go_on(&self, began: Instant, resume: Resume, saved: f64, go_live: GoLive) -> Rc<Self> {
        let kept = self.entries.borrow()[..resume.keep].to_vec();
        let stored = self.stored.borrow().clone();
        Rc::new(Self::with(began, kept, self.loaded_at.get(), saved, stored, self.stopped_at(), Some(go_live)))
    }

    pub fn is_replaying(&self) -> bool {
        self.next.get() < self.kept.len()
    }

    /// Whether a call was made that is not kept.
    pub fn is_live(&self) -> bool {
        self.is_live.initialized()
    }

    /// When a run from the start would have been here.
    fn time(&self) -> f64 {
        self.saved + self.began.elapsed().as_secs_f64() * 1000.0
    }

    /// A page shows another document or address: what came before no longer matters to it.
    pub fn loaded(&self) {
        if self.is_live.initialized() {
            self.loaded_at.set(self.entries.borrow().iter().rposition(|entry| !entry.is_read).map_or(0, |last| last + 1));
            *self.stored.borrow_mut() = None;
        }
    }

    /// Where a new attempt can start. A changed test builds on everything that had an effect. When the test is the
    /// same, what it tests was changed, so the page loads that anew and only what came before the last load is kept.
    pub fn resume_at(&self, has_test_changed: bool) -> Option<Resume> {
        // A page can be loaded again. What a plugin started goes on as it was before the change.
        if self.cannot_repeat.get() || (self.uses_plugins.get() && !has_test_changed) {
            return None;
        }
        let entries = self.entries.borrow();
        let last = |fits: &dyn Fn(&Entry) -> bool| entries.iter().rposition(fits);
        if has_test_changed {
            let keep = last(&|entry| !entry.is_read && !entry.has_failed).map_or(0, |last| last + 1);
            return Some(Resume { keep, page: None, stored: None });
        }
        let mut pages: Vec<&PagePlace> = Vec::new();
        for page in entries.iter().filter_map(|entry| entry.page.as_ref()) {
            if !pages.iter().any(|known| known.is_same(page)) {
                pages.push(page);
            }
        }
        match pages[..] {
            // Without a page, the last request may have been answered by what is fixed now.
            [] => Some(Resume { keep: last(&|entry| !entry.is_read).unwrap_or(0), page: None, stored: None }),
            [page] => Some(Resume { keep: self.loaded_at.get(), page: Some(page.clone()), stored: self.stored.borrow().clone() }),
            _ => None,
        }
    }

    /// The entry that has to succeed for a new attempt to be ahead of this one.
    pub fn stopped_at(&self) -> usize {
        if self.target > 0 && !self.is_ahead.get() {
            return self.target;
        }
        let entries = self.entries.borrow();
        entries.len() - usize::from(entries.last().is_some_and(|entry| entry.has_failed))
    }

    /// Whether it got to the step it had to get past.
    pub fn has_got_there(&self) -> bool {
        self.entries.borrow().len() > self.target
    }

    /// Whether that step is over. One that acts and was given up may still do so later.
    pub fn is_stuck(&self) -> bool {
        self.entries.borrow().get(self.target).is_some_and(|entry| entry.is_read || entry.end.is_some())
    }

    /// Milliseconds after which going on is no longer quicker than starting over.
    pub fn patience(&self, body_start: f64) -> f64 {
        const MARGIN: f64 = 500.0;
        let entries = self.entries.borrow();
        let start = entries.get(self.stopped_at()).map(|entry| entry.start);
        start.or_else(|| entries.last()?.end).unwrap_or(body_start) + MARGIN
    }

    /// Milliseconds a new attempt would not have to spend again.
    pub fn saving(&self, has_test_changed: bool, body_start: f64) -> Option<f64> {
        let resume = self.resume_at(has_test_changed)?;
        let Some(last) = resume.keep.checked_sub(1) else { return Some(body_start) };
        self.entries.borrow()[last].end
    }
}

/// Does `work` and remembers the outcome, or answers with the one remembered.
pub async fn perform<T: Clone + 'static, E: Clone + 'static>(
    world: &World,
    key: impl FnOnce() -> String,
    is_read: bool,
    page: Option<PagePlace>,
    work: impl Future<Output = Result<T, E>>,
) -> Result<Result<T, E>, Diverged> {
    let journal = world.journal.borrow().clone();
    let Some(journal) = journal else { return Ok(work.await) };
    let key = key();
    let position = journal.next.get();
    journal.next.set(position + 1);
    let kept = journal.kept.get(position);
    if journal.diverged.get() || kept.is_some_and(|kept| kept.key != key) {
        journal.diverged.set(true);
        return Err(Diverged);
    }
    if let Some(kept) = kept {
        journal.entries.borrow_mut().push(kept.clone());
        if let Some(page) = &page {
            page.restore(kept.url.clone());
        }
        let outcome = kept.outcome.as_ref().and_then(|outcome| outcome.downcast_ref::<Result<T, E>>());
        return outcome.cloned().ok_or(Diverged);
    }
    let place = {
        let mut entries = journal.entries.borrow_mut();
        let entry =
            Entry { key, is_read, page: page.clone(), start: 0.0, end: None, outcome: None, has_failed: false, url: None };
        entries.push(entry);
        entries.len() - 1
    };
    let go_live = async {
        let go_live = journal.go_live.borrow_mut().take();
        if let Some(go_live) = go_live {
            go_live().await;
        }
    };
    journal.is_live.get_or_init(|| go_live).await;
    if let Some(page) = page.as_ref().filter(|_| !is_read)
        && journal.stored.borrow().is_none()
    {
        let stored = page.stored(world).await;
        *journal.stored.borrow_mut() = stored;
    }
    // Before the step, as one that is given up never gets further.
    let start = journal.time();
    journal.entries.borrow_mut()[place].start = start;
    let outcome = work.await;
    if outcome.is_ok() && position >= journal.target {
        journal.is_ahead.set(true);
    }
    let entry = &mut journal.entries.borrow_mut()[place];
    entry.end = Some(journal.time());
    entry.has_failed = outcome.is_err();
    entry.url = page.and_then(|page| page.url());
    entry.outcome = Some(Rc::new(outcome.clone()));
    Ok(outcome)
}

// --- time and chance ---

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Time,
    Random,
}

/// Values of clocks and generators, given again in the same order when a test is replayed.
#[derive(Default)]
pub struct Chance {
    values: RefCell<Vec<(Kind, f64)>>,
    next: Cell<usize>,
}

thread_local! {
    /// Where the code that runs right now takes its values from.
    static CHANCE: RefCell<Option<Rc<Chance>>> = const { RefCell::new(None) };
}

pub fn draw(kind: Kind, make: impl FnOnce() -> f64) -> f64 {
    /// A test that polls a clock would fill the memory.
    const MOST: usize = 10_000;
    let Some(chance) = CHANCE.with_borrow(Clone::clone) else { return make() };
    let position = chance.next.get();
    chance.next.set(position + 1);
    let mut values = chance.values.borrow_mut();
    match values.get(position) {
        Some((known, value)) if *known == kind => return *value,
        _ => {}
    }
    let value = make();
    if position < values.len() {
        values[position] = (kind, value);
    } else if position < MOST {
        values.push((kind, value));
    }
    value
}

impl Chance {
    /// Has everything take its values from here until the answer is dropped.
    pub fn hold(self: &Rc<Self>) -> Held {
        self.next.set(0);
        CHANCE.set(Some(Rc::clone(self)));
        Held
    }

    /// Leaves what has not been drawn again to chance.
    pub fn forget_rest(&self) {
        self.values.borrow_mut().truncate(self.next.get());
    }
}

pub struct Held;

impl Drop for Held {
    fn drop(&mut self) {
        CHANCE.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_the_same_values_again() {
        let chance = Rc::new(Chance::default());
        let held = chance.hold();
        assert!((draw(Kind::Random, || 0.25) - 0.25).abs() < f64::EPSILON);
        assert!((draw(Kind::Time, || 7.0) - 7.0).abs() < f64::EPSILON);
        drop(held);
        let _held = chance.hold();
        assert!((draw(Kind::Random, || 0.5) - 0.25).abs() < f64::EPSILON);
        chance.forget_rest();
        assert!((draw(Kind::Time, || 8.0) - 8.0).abs() < f64::EPSILON);
    }
}
