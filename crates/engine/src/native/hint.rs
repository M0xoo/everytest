//! Tells of a step that seems stuck while it still waits, for a reader who can do something about it.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    pin::pin,
    rc::Rc,
    time::{Duration, Instant},
};

use tokio::time::{sleep, timeout};

use super::{
    World,
    steps::{self, RunningTest, Timeline, tenths},
};
use crate::event::{self, Event};

const OFTEN: Duration = Duration::from_millis(500);
/// How long a step has to take before anybody hears of it.
const LONG: Duration = Duration::from_secs(5);
/// How long the page has to look the same meanwhile, without a request.
const STILL: Duration = Duration::from_secs(3);
/// A page that shows a dialog answers nobody.
const PATIENCE: Duration = Duration::from_secs(1);
/// These need the place where they land for themselves.
const AIMED: &[&str] = &["click", "hover", "tap", "check", "uncheck"];

/// Looks at what `step` waits for as long as `work` goes on, and tells once if that is not there and nothing moves. What
/// has `parts` is no wait of its own.
pub async fn during<T>(world: &World, test: &Rc<RunningTest>, step: u64, parts: &Timeline, work: impl Future<Output = T>) -> T {
    let watching = async {
        let began = Instant::now();
        let (mut looked, mut same_since) = (None, began);
        loop {
            sleep(OFTEN).await;
            if began.elapsed() + STILL < LONG {
                continue;
            }
            if parts.has_steps() {
                return;
            }
            let found = timeout(PATIENCE, steps::aside(look(world, test))).await.ok().flatten();
            let now = found.as_ref().map(|(_, now)| *now);
            if now.is_none() || now != looked || !test.is_quiet_for(STILL) {
                (looked, same_since) = (now, Instant::now());
            } else if began.elapsed() >= LONG && same_since.elapsed() >= STILL {
                let Some((stuck, _)) = found else { continue };
                let Stuck { view, covered } = stuck;
                let (at, limit) = (tenths(test.started.elapsed()), tenths(test.limit()));
                world.console.happened(|| Event::Stuck { test: test.id.clone(), step, at, limit, covered, view });
                return;
            }
        }
    };
    let (mut work, watching) = (pin!(work), pin!(watching));
    tokio::select! {
        biased;
        outcome = &mut work => outcome,
        () = watching => work.await,
    }
}

struct Stuck {
    view: event::Seen,
    covered: Option<String>,
}

/// The page, and what stands for how it looks, if what the test waits for is not there or lies under something.
async fn look(world: &World, test: &RunningTest) -> Option<(Stuck, u64)> {
    let waiting = test.waiting.borrow().clone()?;
    if waiting.page.is_closed() {
        return None;
    }
    let mut page = waiting.page.look(world, waiting.target).await?;
    let covered = page.covered.take().filter(|_| AIMED.contains(&waiting.action.as_str()));
    if page.unloaded.is_some() || !page.missing && covered.is_none() {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    (&page.url, &page.title, &page.outline, &covered).hash(&mut hasher);
    Some((Stuck { view: event::of_page(&mut page), covered }, hasher.finish()))
}
