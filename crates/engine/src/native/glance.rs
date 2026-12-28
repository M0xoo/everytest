//! Pictures of what a test does, for those who watch it.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    pin::pin,
    rc::Rc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio::time::{sleep, timeout};

use super::{
    World,
    network::Request,
    steps::{RunningTest, tenths},
};
use crate::event::{Event, Shown};

const OFTEN: Duration = Duration::from_millis(250);
/// A page that shows a dialog is not drawn until someone answers it.
const PATIENCE: Duration = Duration::from_secs(1);

/// Takes pictures for as long as `work` goes on.
pub async fn during<T>(world: &World, test: &Rc<RunningTest>, work: impl Future<Output = T>) -> T {
    let watching = async {
        loop {
            sleep(OFTEN).await;
            take(world, test).await;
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
    tell(world, test, world.console.is_pictured()).await;
}

/// The same with a picture in any case, for a test that failed.
pub async fn take_last(world: &World, test: &RunningTest) {
    tell(world, test, true).await;
}

async fn tell(world: &World, test: &RunningTest, wants_picture: bool) {
    let at = tenths(test.started.elapsed());
    let Ok(Some(shows)) = timeout(PATIENCE, look(world, test, wants_picture)).await else { return };
    let mut hasher = DefaultHasher::new();
    let (Shown::Picture(said) | Shown::File(said) | Shown::Text(said)) = &shows;
    said.hash(&mut hasher);
    let look = hasher.finish();
    if test.glanced.replace(look) != look {
        world.console.happened(|| Event::Screen { test: test.id.clone(), at, shows });
    }
}

async fn look(world: &World, test: &RunningTest, wants_picture: bool) -> Option<Shown> {
    let last = test.last_call.borrow().clone();
    if let Some(last) = last.filter(|last| !last.page.is_closed()) {
        return if wants_picture { last.page.glance(world).await.map(Shown::Picture) } else { None };
    }
    let connection = test.connections.borrow().last().cloned()?;
    connection.glance(world, wants_picture).await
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
            start: (tenths(test.started.elapsed()) - since).max(0.0),
            duration: timing.total().max(0.0),
            method: request.method(),
            url: request.url(),
            kind: request.resource_type().to_owned(),
            status: request.answered().map(|answer| answer.status()),
            error: request.failed(),
        }
    });
}
