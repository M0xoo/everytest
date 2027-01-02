//! Pictures of what a test does, for those who watch it.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    pin::pin,
    rc::Rc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio::time::{Instant, sleep, timeout};

use super::{
    World,
    network::Request,
    steps::{self, RunningTest, tenths},
};
use crate::event::{Event, Shown};

const OFTEN: Duration = Duration::from_millis(250);
/// A page that shows a dialog is not drawn until someone answers it.
const PATIENCE: Duration = Duration::from_secs(1);
/// There is no other picture of a failure, and a large one takes a while on a busy computer.
const LAST: Duration = Duration::from_secs(5);

struct Late;

/// Takes pictures for as long as `work` goes on.
pub async fn during<T>(world: &World, test: &Rc<RunningTest>, work: impl Future<Output = T>) -> T {
    let watching = async {
        loop {
            sleep(OFTEN).await;
            steps::aside(take(world, test)).await;
        }
    };
    let (mut work, watching) = (pin!(work), pin!(watching));
    tokio::select! {
        biased;
        outcome = &mut work => outcome,
        () = watching => work.await,
    }
}

/// Tells how the screen looks, unless it still looks the same. No step waits for a picture that nobody asked for.
pub async fn take(world: &World, test: &RunningTest) {
    let _ = tell(world, test, world.console.is_pictured(), PATIENCE).await;
}

/// The same with a picture in any case, for a test that failed. It says so when none came in time.
pub async fn take_last(world: &World, test: &RunningTest) {
    let has_dialog = test.last_call.borrow().as_ref().is_some_and(|last| last.page.has_dialog());
    let patience = if has_dialog { PATIENCE } else { LAST };
    let is_late = tell(world, test, true, patience).await.is_err();
    test.lacks_picture.set(is_late.then_some(if has_dialog {
        "The page showed a dialog when the test failed, so it was not drawn."
    } else {
        "The screen was not drawn within 5 seconds after the test failed."
    }));
}

/// Fails when the time ran out.
async fn tell(world: &World, test: &RunningTest, wants_picture: bool, patience: Duration) -> Result<(), Late> {
    let (at, asked) = (tenths(test.started.elapsed()), Instant::now());
    let Ok(Some(shows)) = timeout(patience, look(world, test, wants_picture, patience)).await else {
        // A plugin that gives up by itself may answer just before the time is over here.
        return if asked.elapsed() >= patience { Err(Late) } else { Ok(()) };
    };
    let mut hasher = DefaultHasher::new();
    let (Shown::Picture(said) | Shown::File(said) | Shown::Text(said)) = &shows;
    said.hash(&mut hasher);
    let look = hasher.finish();
    if test.glanced.replace(look) != look {
        world.console.happened(|| Event::Screen { test: test.id.clone(), at, shows });
    }
    Ok(())
}

async fn look(world: &World, test: &RunningTest, wants_picture: bool, patience: Duration) -> Option<Shown> {
    let last = test.last_call.borrow().clone();
    if let Some(last) = last.filter(|last| wants_picture && !last.page.is_closed()) {
        return last.page.glance(world, patience).await.map(Shown::Picture);
    }
    let connection = test.connections.borrow().last().cloned()?;
    connection.glance(world, wants_picture, patience).await
}

/// Like [`tenths`], as a longer number may come out of JSON as another one.
fn rounded(milliseconds: f64) -> f64 {
    (milliseconds.max(0.0) * 10.0).round() / 10.0
}

/// Tells of a request that has ended.
pub fn request(world: &World, request: &Request) {
    let Some(test) = world.test() else { return };
    world.console.happened(|| {
        let timing = request.timing();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0;
        let since = (now - timing.start).max(0.0);
        Event::Request {
            test: test.id.clone(),
            start: rounded(tenths(test.started.elapsed()) - since),
            duration: rounded(timing.total()),
            method: request.method(),
            url: request.url(),
            kind: request.resource_type().to_owned(),
            status: request.answered().map(|answer| answer.status()),
            error: request.failed(),
        }
    });
}
